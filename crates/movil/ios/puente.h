// Lo que ofrece la parte en Rust (crates/movil/src/ios.rs). Todo desde el hilo principal.
#pragma once
#include <stdbool.h>
#include <stdint.h>

void puente_inicio(const char *dir, const char *registro, const char *nombre, const char *sistema);
bool puente_fotograma(uint32_t w, uint32_t h);
void puente_toque(int32_t fase, int32_t id, float x, float y);
void puente_texto(const char *t);
void puente_tecla(const char *nombre, bool pulsada, bool fisico);
void puente_atras(void);
void puente_mando(bool conectado, uint16_t botones, bool central, const float *ejes);
bool puente_quiere_teclado(void);
float puente_campo(void);
bool puente_jugando(void);
void puente_registro(const char *t);
