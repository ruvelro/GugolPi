// Núcleo nativo experimental de Super PI: dígitos de π por AGM (Gauss-Legendre) y FFT.
//
// La aritmética de precisión múltiple y la FFT son las de Takuya Ooura (pi_fftcs.c y
// fftsg_hx.c, incluidas sin modificar en third_party/pi_fftc6). Este fichero y superpi.cpp
// sólo ponen la interfaz, la reserva de memoria, el bucle AGM y la medición.
#pragma once

#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace gugolpi::native {

// Un tamaño con nombre, como los de Super PI: K = 1024 dígitos, M = 1 048 576.
struct PiSize {
    std::string_view label;
    std::uint64_t digits;
};

inline constexpr PiSize kPiSizes[] = {
    {"16K", 1ULL << 14},  {"32K", 1ULL << 15},  {"64K", 1ULL << 16}, {"128K", 1ULL << 17},
    {"256K", 1ULL << 18}, {"512K", 1ULL << 19}, {"1M", 1ULL << 20},  {"2M", 1ULL << 21},
    {"4M", 1ULL << 22},   {"8M", 1ULL << 23},   {"16M", 1ULL << 24}, {"32M", 1ULL << 25},
};

// Últimos decimales que no se garantizan. El cálculo trabaja con exactamente los dígitos
// pedidos, sin cifras de guarda, así que el redondeo acumulado ensucia el final.
inline constexpr std::size_t kPiUncheckedTailDigits = 16;

struct PiConfig {
    std::uint64_t digits = 1ULL << 20;
};

// Tiempo de una iteración del AGM (el «loop» de Super PI).
struct PiLoop {
    int index = 0;
    double seconds = 0.0;
    double cumulative_seconds = 0.0;  // desde el arranque del cálculo, valores iniciales incluidos
};

struct PiResult {
    std::uint64_t digits = 0;        // decimales calculados
    std::uint64_t fft_length = 0;    // puntos de la FFT real
    int radix = 0;                   // base de los limbs (10 000 con double)
    std::uint64_t memory_bytes = 0;  // memoria reservada para el cálculo
    double seconds = 0.0;            // tiempo total del cálculo
    double initial_seconds = 0.0;    // valores iniciales (dos raíces cuadradas)
    double final_seconds = 0.0;      // fórmula final (un inverso y tres productos)
    std::vector<PiLoop> loops;
    std::string decimals;  // los `digits` decimales, sin el «3.»
};

// Busca un tamaño con nombre ("1M"); sin coincidencia devuelve nullopt.
std::optional<std::uint64_t> pi_size_from_label(std::string_view label);

// Calcula π. Reservar memoria, elegir la base y convertir los dígitos a texto quedan fuera
// del tiempo medido. Lanza std::invalid_argument si el tamaño no es calculable y
// std::runtime_error si el resultado no tiene la forma esperada.
PiResult run_pi(const PiConfig& config);

}  // namespace gugolpi::native
