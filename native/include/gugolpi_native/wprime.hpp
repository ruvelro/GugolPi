// Núcleo nativo experimental de wPrime: raíces cuadradas de 1..N por Newton-Raphson.
//
// Sigue la descripción pública del autor de wPrime (no hay código fuente del original):
// arrancar en k/2, iterar Newton sobre f(x) = x² − k hasta que cambie el signo del paso,
// afinar con un número fijo de iteraciones y comprobar que x² = k.
#pragma once

#include <cstdint>
#include <optional>
#include <string_view>
#include <vector>

namespace gugolpi::native {

// Un tamaño con nombre, como los de wPrime.
struct WPrimeSize {
    std::string_view label;  // "32M"
    std::uint64_t count;     // se calculan las raíces de 1..count
};

// Tamaños con nombre. Para añadir uno basta una línea aquí.
inline constexpr WPrimeSize kWPrimeSizes[] = {
    {"32M", 32'000'000ULL},
    {"1024M", 1'024'000'000ULL},
};

// Iteraciones de afinado tras el cambio de signo. El original habla de «un número fijo» sin
// decir cuál; 4 es una suposición, la misma que usa el módulo Radical.
inline constexpr int kRefineIterations = 4;

// Tolerancia relativa de la comprobación x² = k.
inline constexpr double kRelativeTolerance = 0x1p-50;

struct WPrimeConfig {
    std::uint64_t count = 32'000'000ULL;
    unsigned threads = 1;  // 0 = tantos como CPU lógicas
};

struct WPrimeResult {
    std::uint64_t count = 0;
    unsigned threads = 0;
    double seconds = 0.0;                // tiempo de pared del cálculo, hilos incluidos
    std::uint64_t errors = 0;            // valores de k cuya raíz no cumple x² = k
    std::vector<double> thread_seconds;  // tiempo de cada hilo

    bool verified() const { return errors == 0; }
};

// Busca un tamaño con nombre ("32M"); sin coincidencia devuelve nullopt.
std::optional<std::uint64_t> wprime_size_from_label(std::string_view label);

// Raíz cuadrada de k por Newton-Raphson, sin usar la instrucción sqrt del procesador.
double newton_sqrt(double k) noexcept;

// Calcula y comprueba las raíces de 1..config.count repartidas entre los hilos pedidos.
// Sólo se mide el cálculo: nada de E/S ocurre dentro del tiempo.
WPrimeResult run_wprime(const WPrimeConfig& config);

}  // namespace gugolpi::native
