# Núcleos nativos experimentales (C++17, sin dependencias externas).
#
#   make            compila build/gugolpi-native
#   make clean
#
# Sin -ffast-math ni -march=native: la aritmética es IEEE 754 estricta y el binario hace el
# mismo trabajo en cualquier CPU de la misma arquitectura.

CC       ?= cc
CXX      ?= c++
CFLAGS   ?= -O2
CXXFLAGS ?= -O2 -std=c++17 -Wall -Wextra -Wpedantic
LDFLAGS  ?= -pthread
LDLIBS   ?= -lm

BUILD   := build
TARGET  := $(BUILD)/gugolpi-native
SOURCES := src/main.cpp src/superpi.cpp src/wprime.cpp
HEADERS := include/gugolpi_native/superpi.hpp include/gugolpi_native/wprime.hpp

# Código de Takuya Ooura, compilado tal cual. pi_fftcs.c trae su propio main() interactivo; se
# renombra al compilar para poder enlazar sus rutinas sin tocar el fichero.
OOURA   := third_party/pi_fftc6
OOURA_OBJECTS := $(BUILD)/pi_fftcs.o $(BUILD)/fftsg_hx.o

$(TARGET): $(SOURCES) $(HEADERS) $(OOURA_OBJECTS)
	$(CXX) $(CXXFLAGS) -Iinclude $(SOURCES) $(OOURA_OBJECTS) $(LDFLAGS) $(LDLIBS) -o $@

$(BUILD)/pi_fftcs.o: $(OOURA)/pi_fftcs.c $(OOURA)/config.h
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -w -Dmain=pi_fftcs_original_main -I$(OOURA) -c $< -o $@

$(BUILD)/fftsg_hx.o: $(OOURA)/fftsg_hx.c $(OOURA)/config.h
	@mkdir -p $(BUILD)
	$(CC) $(CFLAGS) -w -I$(OOURA) -c $< -o $@

.PHONY: clean
clean:
	rm -rf $(BUILD)
