#include "gugolpi_native/superpi.hpp"

#include <cfloat>
#include <chrono>
#include <climits>
#include <stdexcept>

// Rutinas de precisión múltiple de pi_fftcs.c (T. Ooura), compiladas sin modificar con sus
// tipos por defecto: fft_int = int, fft_float = double y limbs de 16 bits (short).
//
// Un número es un vector de int: [0] el signo, [1] el exponente en limbs y, a partir de [2],
// los limbs guardados como short. Todas las rutinas reciben `n` (limbs), la base y, las que
// multiplican, la longitud de la FFT y sus vectores de trabajo.
extern "C" {
void mp_add(int n, int radix, int in1[], int in2[], int out[]);
void mp_sub(int n, int radix, int in1[], int in2[], int out[]);
void mp_imul(int n, int radix, int in1[], int in2, int out[]);
int mp_idiv(int n, int radix, int in1[], int in2, int out[]);
void mp_idiv_2(int n, int radix, int in[], int out[]);
double mp_mul_radix_test(int n, int radix, int nfft, double tmpfft[]);
void mp_mul(int n, int radix, int in1[], int in2[], int out[], int tmp[], int nfft,
            double tmp1fft[], double tmp2fft[], double tmp3fft[]);
void mp_mulhf(int n, int radix, int in1[], int in2[], int out[], int tmp[], int nfft,
              double in1fft[], double tmpfft[]);
void mp_squhf_use_infft(int n, int radix, double infft[], int in[], int out[], int tmp[],
                        int nfft, double tmpfft[]);
void mp_squh(int n, int radix, int in[], int out[], int nfft, double outfft[]);
int mp_inv(int n, int radix, int in[], int out[], int tmp1[], int tmp2[], int nfft,
           double tmp1fft[], double tmp2fft[]);
int mp_sqrt(int n, int radix, int in[], int out[], int tmp1[], int tmp2[], int nfft,
            double tmp1fft[], double tmp2fft[]);
int mp_invisqrt(int n, int radix, int in, int out[], int tmp1[], int tmp2[], int nfft,
                double tmp1fft[], double tmp2fft[]);
void mp_sscanf(int n, int log10_radix, char in[], int out[]);
}

namespace gugolpi::native {

namespace {

using Clock = std::chrono::steady_clock;

double seconds_between(Clock::time_point from, Clock::time_point to) {
    return std::chrono::duration<double>(to - from).count();
}

// Margen de error de redondeo admitido al elegir la base; el de config.h de Ooura.
constexpr double kFftErrorMargin = 0.4;

// Mayor FFT admitida: 2^26 puntos dan 256M dígitos y mantienen los índices dentro de int.
constexpr std::uint64_t kMaxFftLength = 1ULL << 26;
constexpr std::uint64_t kMinDigits = 1024;

// Un número de precisión múltiple con el formato de Ooura y memoria propia.
class MpNumber {
public:
    explicit MpNumber(int limbs)
        : words_(2 + (static_cast<std::size_t>(limbs) * sizeof(short) + sizeof(int) - 1) /
                         sizeof(int)) {}

    int* data() { return words_.data(); }
    int sign() const { return words_[0]; }
    int exponent() const { return words_[1]; }
    const short* limbs() const { return reinterpret_cast<const short*>(words_.data() + 2); }
    std::size_t bytes() const { return words_.size() * sizeof(int); }

private:
    std::vector<int> words_;
};

// Base 10^k elegida para una longitud de FFT.
struct Radix {
    int value = 10;
    int log10 = 1;
};

// Elige la mayor base 10^k cuyo error de redondeo en la FFT queda bajo el margen, igual que
// pi_fftcs: mide el error con base 10 y lo extrapola (crece con el cuadrado de la base). El
// tope lo pone el limb de 16 bits. Con double sale 10^4: cuatro decimales por punto de FFT.
Radix choose_radix(int limbs, int fft_length, std::vector<double>& scratch) {
    Radix radix;
    double error = mp_mul_radix_test(limbs, radix.value, fft_length, scratch.data());
    error += DBL_EPSILON * (static_cast<double>(limbs) * radix.value * radix.value / 4);
    while (100 * error < kFftErrorMargin && radix.value <= SHRT_MAX / 20) {
        error *= 100;
        ++radix.log10;
        radix.value *= 10;
    }
    return radix;
}

// Carga una constante decimal ("1", "0.625") en un número.
void load_decimal(int limbs, int log10_radix, const char* text, MpNumber& out) {
    std::string buffer(text);
    mp_sscanf(limbs, log10_radix, buffer.data(), out.data());
}

// Pasa el resultado a texto. π debe llegar como +3,… con exponente 0; cualquier otra cosa
// indica un cálculo roto.
std::string decimals_of(const MpNumber& pi, int limbs, int log10_radix, std::uint64_t digits) {
    const short* limb = pi.limbs();
    if (pi.sign() != 1 || pi.exponent() != 0 || limb[0] != 3) {
        throw std::runtime_error("el resultado no es 3,…: cálculo incorrecto");
    }
    std::string text;
    text.reserve(static_cast<std::size_t>(limbs) * log10_radix);
    char group[8];
    // El primer limb es el 3; los dos últimos son de guarda de la propia representación.
    for (int j = 1; j < limbs - 1; ++j) {
        int value = limb[j];
        for (int k = log10_radix - 1; k >= 0; --k) {
            group[k] = static_cast<char>('0' + value % 10);
            value /= 10;
        }
        text.append(group, static_cast<std::size_t>(log10_radix));
    }
    text.resize(digits);
    return text;
}

}  // namespace

std::optional<std::uint64_t> pi_size_from_label(std::string_view label) {
    for (const PiSize& size : kPiSizes) {
        if (size.label == label) {
            return size.digits;
        }
    }
    return std::nullopt;
}

PiResult run_pi(const PiConfig& config) {
    if (config.digits < kMinDigits) {
        throw std::invalid_argument("el tamaño mínimo son 1024 dígitos");
    }

    // ---- Preparación (fuera del tiempo medido) ----
    //
    // Con base 10^4 hacen falta digits/4 puntos de FFT, redondeados a potencia de dos: los
    // tamaños de Super PI (2^k dígitos) encajan exactos. Si la prueba de base diera menos de
    // cuatro decimales por punto, se dobla la FFT hasta cubrir los dígitos pedidos.
    std::uint64_t fft_length = 4;
    while (4 * fft_length < config.digits) {
        fft_length *= 2;
    }
    Radix radix;
    std::vector<double> d1;
    for (;; fft_length *= 2) {
        if (fft_length > kMaxFftLength) {
            throw std::invalid_argument("tamaño demasiado grande para este núcleo");
        }
        d1.assign(fft_length + 2, 0.0);
        radix = choose_radix(static_cast<int>(fft_length) + 2, static_cast<int>(fft_length), d1);
        if (static_cast<std::uint64_t>(radix.log10) * fft_length >= config.digits) {
            break;
        }
    }
    const int nfft = static_cast<int>(fft_length);
    const int n = nfft + 2;  // limbs de cada número
    const int base = radix.value;

    // Seis números de trabajo y tres vectores de FFT: unos 36 bytes por punto de FFT, la
    // variante de pi_fftcs que ahorra memoria. Los vectores nacen a cero, así que sus páginas
    // ya están tocadas cuando arranca el reloj.
    MpNumber a(n), b(n), c(n), e(n), i1(n), i2(n);
    std::vector<double> d2(fft_length + 2, 0.0);
    std::vector<double> d3(fft_length + 2, 0.0);

    PiResult result;
    result.fft_length = fft_length;
    result.radix = base;
    result.memory_bytes = 6 * a.bytes() + 3 * d1.size() * sizeof(double);

    // ---- Cálculo (todo lo que sigue se mide) ----
    //
    // Variante de Ooura de la fórmula de Gauss-Legendre (README de pi_fftc6):
    //
    //   c = 1/√8;  a = 1 + 3c;  b = √a;  e = b − 0,625;  b = 2b;  c = e − c;  a = a + e
    //   repetir:  e = (a + b)/2;  b = √(a·b);  e = e − b;  b = 2b;  c = c − e;  a = e + b
    //   π = (a² − e − e/2) / (a·c − e) / npow,   con e = e²/4 y a = a + b
    const auto start = Clock::now();

    // Valores iniciales: «The initial value finished» de Super PI.
    mp_invisqrt(n, base, 8, c.data(), i1.data(), i2.data(), nfft, d1.data(), d2.data());
    mp_imul(n, base, c.data(), 3, e.data());
    load_decimal(n, radix.log10, "1", a);
    mp_add(n, base, a.data(), e.data(), a.data());
    mp_sqrt(n, base, a.data(), b.data(), i1.data(), i2.data(), nfft, d1.data(), d2.data());
    load_decimal(n, radix.log10, "0.625", e);
    mp_sub(n, base, b.data(), e.data(), e.data());
    mp_add(n, base, b.data(), b.data(), b.data());
    mp_sub(n, base, e.data(), c.data(), c.data());
    mp_add(n, base, a.data(), e.data(), a.data());

    auto mark = Clock::now();
    result.initial_seconds = seconds_between(start, mark);

    // Iteraciones del AGM. Cada una cuesta un producto y una raíz cuadrada a precisión
    // completa, y dobla los dígitos correctos; `e` es la diferencia entre las dos medias, y su
    // exponente dice cuántos limbs coinciden ya.
    int npow = 4;
    int matching_limbs = 0;
    do {
        npow *= 2;
        mp_add(n, base, a.data(), b.data(), e.data());  // e = (a + b) / 2
        mp_idiv_2(n, base, e.data(), e.data());
        mp_mul(n, base, a.data(), b.data(), a.data(), i1.data(), nfft, d1.data(), d2.data(),
               d3.data());  // a = a · b
        mp_sqrt(n, base, a.data(), b.data(), i1.data(), i2.data(), nfft, d1.data(),
                d2.data());                             // b = √(a · b)
        mp_sub(n, base, e.data(), b.data(), e.data());  // e = e − b
        mp_add(n, base, b.data(), b.data(), b.data());  // b = 2b
        mp_sub(n, base, c.data(), e.data(), c.data());  // c = c − e
        mp_add(n, base, e.data(), b.data(), a.data());  // a = e + b

        matching_limbs = (e.sign() == 0) ? n : -e.exponent();

        const auto now = Clock::now();
        PiLoop loop;
        loop.index = static_cast<int>(result.loops.size()) + 1;
        loop.seconds = seconds_between(mark, now);
        loop.cumulative_seconds = seconds_between(start, now);
        result.loops.push_back(loop);
        mark = now;
        // Se para cuando coincide más de un cuarto de los limbs: la fórmula final recupera
        // el resto.
    } while (4 * matching_limbs <= n);

    // Fórmula final: π = (a² − e − e/2) / (a·c − e) / npow.
    mp_idiv_2(n, base, e.data(), e.data());
    mp_squh(n, base, e.data(), e.data(), nfft, d1.data());  // e = e² / 4
    mp_add(n, base, a.data(), b.data(), a.data());          // a = a + b
    mp_mulhf(n, base, a.data(), c.data(), c.data(), i1.data(), nfft, d1.data(), d2.data());
    mp_sub(n, base, c.data(), e.data(), c.data());          // c = a·c − e
    mp_inv(n, base, c.data(), b.data(), i1.data(), i2.data(), nfft, d2.data(), d3.data());
    mp_squhf_use_infft(n, base, d1.data(), a.data(), a.data(), i1.data(), nfft, d2.data());
    mp_sub(n, base, a.data(), e.data(), a.data());
    mp_idiv_2(n, base, e.data(), e.data());
    mp_sub(n, base, a.data(), e.data(), a.data());          // a = a² − e − e/2
    mp_mul(n, base, a.data(), b.data(), a.data(), i1.data(), nfft, d1.data(), d2.data(),
           d3.data());
    mp_idiv(n, base, a.data(), npow, a.data());

    const auto end = Clock::now();
    result.final_seconds = seconds_between(mark, end);
    result.seconds = seconds_between(start, end);

    // ---- Salida (fuera del tiempo medido) ----
    result.digits = config.digits;
    result.decimals = decimals_of(a, n, radix.log10, config.digits);
    return result;
}

}  // namespace gugolpi::native
