// gugolpi-native: ejecutable de prueba de los núcleos nativos experimentales.
//
//   gugolpi-native pi     --size 1M  [--digits-out FICHERO] [--json] [--debug]
//   gugolpi-native wprime --size 32M [--threads N] [--json] [--debug]
//
// Sin --json imprime un resumen legible; con --json, una línea que la CLI de GugolPi lee.
// --debug añade trazas por stderr (compilador, parámetros elegidos, detalle del resultado).
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <exception>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>

#include "gugolpi_native/superpi.hpp"
#include "gugolpi_native/wprime.hpp"

namespace {

using namespace gugolpi::native;

struct Options {
    std::string test;
    std::string size;  // vacío = el tamaño de referencia del test
    std::string digits_out;
    unsigned threads = 0;
    bool json = false;
    bool debug = false;
};

int usage() {
    std::fprintf(stderr,
                 "uso: gugolpi-native pi     --size <16K…32M|N> [--digits-out FICHERO] [--json] "
                 "[--debug]\n"
                 "     gugolpi-native wprime --size <32M|1024M|N> [--threads N] [--json] "
                 "[--debug]\n");
    return 1;
}

bool parse_unsigned(const char* text, std::uint64_t& out) {
    char* end = nullptr;
    const unsigned long long value = std::strtoull(text, &end, 10);
    if (end == text || *end != '\0') {
        return false;
    }
    out = value;
    return true;
}

bool parse_options(int argc, char** argv, Options& options) {
    if (argc < 2) {
        return false;
    }
    options.test = argv[1];
    for (int i = 2; i < argc; ++i) {
        const std::string_view arg = argv[i];
        if (arg == "--json") {
            options.json = true;
        } else if (arg == "--debug") {
            options.debug = true;
        } else if (arg == "--size" && i + 1 < argc) {
            options.size = argv[++i];
        } else if (arg == "--digits-out" && i + 1 < argc) {
            options.digits_out = argv[++i];
        } else if (arg == "--threads" && i + 1 < argc) {
            std::uint64_t threads = 0;
            if (!parse_unsigned(argv[++i], threads) || threads > 4096) {
                return false;
            }
            options.threads = static_cast<unsigned>(threads);
        } else {
            return false;
        }
    }
    return true;
}

// Traza común de --debug: con qué se compiló y en qué máquina corre.
void debug_build() {
#if defined(_MSC_VER)
    std::fprintf(stderr, "compilador: MSVC %d\n", _MSC_FULL_VER);
#elif defined(__VERSION__)
    std::fprintf(stderr, "compilador: %s\n", __VERSION__);
#endif
    std::fprintf(stderr,
                 "C++ %ld · int %zu bytes · short %zu · double %zu · puntero %zu · "
                 "CPU lógicas %u\n",
                 static_cast<long>(__cplusplus), sizeof(int), sizeof(short), sizeof(double),
                 sizeof(void*), std::thread::hardware_concurrency());
}

// Escribe «3.» y los decimales en un fichero; devuelve false si no se pudo.
bool write_digits(const std::string& path, const std::string& decimals) {
    std::FILE* file = std::fopen(path.c_str(), "wb");
    if (file == nullptr) {
        return false;
    }
    const bool ok = std::fputs("3.", file) >= 0 &&
                    std::fwrite(decimals.data(), 1, decimals.size(), file) == decimals.size() &&
                    std::fputc('\n', file) != EOF;
    return std::fclose(file) == 0 && ok;
}

int run_pi_command(const Options& options) {
    const std::string size = options.size.empty() ? "1M" : options.size;
    PiConfig config;
    if (const auto named = pi_size_from_label(size)) {
        config.digits = *named;
    } else if (!parse_unsigned(size.c_str(), config.digits)) {
        std::fprintf(stderr, "tamaño desconocido: %s\n", size.c_str());
        return 1;
    }

    if (options.debug) {
        debug_build();
        std::fprintf(stderr, "pi: tamaño %s = %llu dígitos pedidos\n", size.c_str(),
                     static_cast<unsigned long long>(config.digits));
    }

    PiResult result;
    try {
        result = run_pi(config);
    } catch (const std::invalid_argument& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 1;
    } catch (const std::exception& error) {
        std::fprintf(stderr, "%s\n", error.what());
        return 2;
    }

    if (options.debug) {
        const std::size_t tail = result.decimals.size() < 32 ? 0 : result.decimals.size() - 32;
        std::fprintf(stderr,
                     "pi: FFT de %llu puntos · base %d · %llu bytes · %zu loops · "
                     "inicio %.6f s · final %.6f s · total %.6f s\n",
                     static_cast<unsigned long long>(result.fft_length), result.radix,
                     static_cast<unsigned long long>(result.memory_bytes), result.loops.size(),
                     result.initial_seconds, result.final_seconds, result.seconds);
        std::fprintf(stderr, "pi: %zu decimales · empieza 3.%.32s · acaba %s\n",
                     result.decimals.size(), result.decimals.c_str(),
                     result.decimals.c_str() + tail);
    }

    // A partir de aquí el reloj ya está parado: escribir los dígitos no cuenta.
    if (!options.digits_out.empty() && !write_digits(options.digits_out, result.decimals)) {
        std::fprintf(stderr, "no se pudo escribir %s\n", options.digits_out.c_str());
        return 1;
    }

    if (options.json) {
        std::printf("{\"engine\":\"gugolpi-native\",\"test\":\"pi\",\"size\":\"%s\","
                    "\"digits\":%llu,\"fft_length\":%llu,\"radix\":%d,\"memory_bytes\":%llu,"
                    "\"seconds\":%.6f,\"initial_seconds\":%.6f,\"final_seconds\":%.6f,"
                    "\"loops\":[",
                    size.c_str(), static_cast<unsigned long long>(result.digits),
                    static_cast<unsigned long long>(result.fft_length), result.radix,
                    static_cast<unsigned long long>(result.memory_bytes), result.seconds,
                    result.initial_seconds, result.final_seconds);
        for (const PiLoop& loop : result.loops) {
            std::printf("%s{\"index\":%d,\"seconds\":%.6f,\"cumulative_seconds\":%.6f}",
                        loop.index == 1 ? "" : ",", loop.index, loop.seconds,
                        loop.cumulative_seconds);
        }
        std::printf("]}\n");
    } else {
        std::printf("Pi nativo %s · FFT de %llu puntos · base %d · %.1f MB\n", size.c_str(),
                    static_cast<unsigned long long>(result.fft_length), result.radix,
                    static_cast<double>(result.memory_bytes) / (1024.0 * 1024.0));
        std::printf("  valores iniciales  %8.3f s\n", result.initial_seconds);
        for (const PiLoop& loop : result.loops) {
            std::printf("  loop %2d  %8.3f s  (acumulado %8.3f s)\n", loop.index, loop.seconds,
                        loop.cumulative_seconds);
        }
        std::printf("  fórmula final      %8.3f s\n", result.final_seconds);
        std::printf("Total: %.3f s · 3.%.40s…\n", result.seconds, result.decimals.c_str());
    }
    return 0;
}

int run_wprime_command(const Options& options) {
    const std::string size = options.size.empty() ? "32M" : options.size;
    WPrimeConfig config;
    config.threads = options.threads;
    if (const auto named = wprime_size_from_label(size)) {
        config.count = *named;
    } else if (!parse_unsigned(size.c_str(), config.count) || config.count == 0) {
        std::fprintf(stderr, "tamaño desconocido: %s\n", size.c_str());
        return 1;
    }

    if (options.debug) {
        debug_build();
        std::fprintf(stderr,
                     "wprime: raíces de 1..%llu · hilos pedidos %u (0 = todas las CPU) · "
                     "afinado %d iteraciones\n",
                     static_cast<unsigned long long>(config.count), config.threads,
                     kRefineIterations);
    }

    const WPrimeResult result = run_wprime(config);

    if (options.debug) {
        for (std::size_t t = 0; t < result.thread_seconds.size(); ++t) {
            std::fprintf(stderr, "wprime: hilo %zu · %.6f s\n", t, result.thread_seconds[t]);
        }
        std::fprintf(stderr, "wprime: %u hilos · %.6f s · %llu errores\n", result.threads,
                     result.seconds, static_cast<unsigned long long>(result.errors));
    }

    if (options.json) {
        std::printf("{\"engine\":\"gugolpi-native\",\"test\":\"wprime\",\"size\":\"%s\","
                    "\"count\":%llu,\"threads\":%u,\"seconds\":%.6f,\"errors\":%llu,"
                    "\"verified\":%s}\n",
                    size.c_str(), static_cast<unsigned long long>(result.count),
                    result.threads, result.seconds,
                    static_cast<unsigned long long>(result.errors),
                    result.verified() ? "true" : "false");
    } else {
        std::printf("wPrime nativo %s · %u hilos · %.3f s · %s\n", size.c_str(),
                    result.threads, result.seconds,
                    result.verified() ? "verificado" : "ERRORES DE VERIFICACIÓN");
    }
    return result.verified() ? 0 : 2;
}

}  // namespace

int main(int argc, char** argv) {
    Options options;
    if (!parse_options(argc, argv, options)) {
        return usage();
    }
    if (options.test == "pi") {
        return run_pi_command(options);
    }
    if (options.test == "wprime") {
        return run_wprime_command(options);
    }
    return usage();
}
