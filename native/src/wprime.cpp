#include "gugolpi_native/wprime.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <thread>

namespace gugolpi::native {

namespace {

using Clock = std::chrono::steady_clock;

double seconds_since(Clock::time_point start) {
    return std::chrono::duration<double>(Clock::now() - start).count();
}

// Lo que acumula un hilo mientras recorre su parte.
struct ThreadTally {
    std::uint64_t errors = 0;
    double seconds = 0.0;
};

// Trabajo de un hilo: los valores first, first + stride, first + 2·stride … hasta count.
//
// El reparto es intercalado a propósito. El coste de una raíz crece con log(k), así que con
// tramos contiguos el hilo que recibe los k más altos trabajaría más que los demás; tomando
// uno de cada `stride` valores todos los hilos ven la misma mezcla de k pequeños y grandes y
// terminan a la vez.
ThreadTally process_interleaved(std::uint64_t first, std::uint64_t stride, std::uint64_t count) {
    const auto start = Clock::now();
    ThreadTally tally;
    for (std::uint64_t k = first; k <= count; k += stride) {
        const double value = static_cast<double>(k);
        const double root = newton_sqrt(value);
        // Comprobación del original: elevar al cuadrado y comparar con k.
        if (std::fabs(root * root - value) > value * kRelativeTolerance) {
            ++tally.errors;
        }
    }
    tally.seconds = seconds_since(start);
    return tally;
}

}  // namespace

std::optional<std::uint64_t> wprime_size_from_label(std::string_view label) {
    for (const WPrimeSize& size : kWPrimeSizes) {
        if (size.label == label) {
            return size.count;
        }
    }
    return std::nullopt;
}

double newton_sqrt(double k) noexcept {
    double x = k * 0.5;  // estimación inicial del original: k / 2

    // Fase 1: Newton hasta que el paso f(x)/f'(x) cambie de signo. Desde k/2 la sucesión baja
    // hacia la raíz con pasos positivos; el primer paso negativo indica que ya la ha cruzado.
    // En coma flotante el paso puede quedarse en cero o no llegar a mover x sin cambiar nunca
    // de signo, y esos dos casos también terminan el bucle: sin ellos no acabaría.
    bool have_previous = false;
    bool previous_positive = false;
    for (;;) {
        const double step = (x * x - k) / (2.0 * x);
        const double next = x - step;
        if (step == 0.0 || next == x) {
            break;
        }
        const bool positive = step > 0.0;
        x = next;
        if (have_previous && positive != previous_positive) {
            break;
        }
        previous_positive = positive;
        have_previous = true;
    }

    // Fase 2: un número fijo de iteraciones más para afinar el resultado.
    for (int i = 0; i < kRefineIterations; ++i) {
        x -= (x * x - k) / (2.0 * x);
    }
    return x;
}

WPrimeResult run_wprime(const WPrimeConfig& config) {
    unsigned threads = config.threads;
    if (threads == 0) {
        threads = std::max(1u, std::thread::hardware_concurrency());
    }

    std::vector<ThreadTally> tallies(threads);
    std::vector<std::thread> workers;
    workers.reserve(threads);

    // El tiempo cubre desde que se lanza el primer hilo hasta que termina el último.
    const auto start = Clock::now();
    for (unsigned t = 0; t < threads; ++t) {
        // El hilo t se queda con k = t + 1, t + 1 + threads, t + 1 + 2·threads …
        workers.emplace_back([&tallies, t, threads, count = config.count] {
            tallies[t] = process_interleaved(t + 1, threads, count);
        });
    }
    for (std::thread& worker : workers) {
        worker.join();
    }
    const double seconds = seconds_since(start);

    WPrimeResult result;
    result.count = config.count;
    result.threads = threads;
    result.seconds = seconds;
    result.thread_seconds.reserve(threads);
    for (const ThreadTally& tally : tallies) {
        result.errors += tally.errors;
        result.thread_seconds.push_back(tally.seconds);
    }
    return result;
}

}  // namespace gugolpi::native
