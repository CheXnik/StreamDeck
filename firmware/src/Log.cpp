#include "Log.h"
#include <esp_attr.h>
#include <esp_system.h>

// .noinit: ядро не обнуляет эту память при старте, поэтому журнал переживает перезагрузку (сбой, сторожевой
// таймер, esp_restart после сна, прошивку). После включения питания там мусор - LogRing::begin его узнаёт
static __NOINIT_ATTR LogRing<LOG_SIZE> ring;

// Пишут loop() и поток Bluetooth (NimBLE): запись целиком, без перемешивания. На одноядерном C3 это просто
// запрет прерываний на время записи - несколько тактов
static portMUX_TYPE mux = portMUX_INITIALIZER_UNLOCKED;

void logBegin() {
  ring.begin();
  logEv(LG_BOOT, (uint8_t)esp_reset_reason(), (uint16_t)ring.boots);
}

void logEv(LogEv ev, uint8_t a, uint16_t b) {
  uint32_t ms = millis();
  portENTER_CRITICAL(&mux);
  ring.push(ms, ev, a, b);
  portEXIT_CRITICAL(&mux);
}

uint32_t logBoots() {
  return ring.boots;
}

uint32_t logFirst() {
  return ring.first();
}

uint32_t logEnd() {
  return ring.seq;
}

uint16_t logRead(uint32_t& from, LogEntry* out, uint16_t max) {
  portENTER_CRITICAL(&mux);
  uint16_t n = ring.read(from, out, max);
  portEXIT_CRITICAL(&mux);
  return n;
}

uint16_t logMs(uint32_t ms) {
  return ms > 0xFFFF ? 0xFFFF : (uint16_t)ms;
}
