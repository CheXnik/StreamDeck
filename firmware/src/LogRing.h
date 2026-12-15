#pragma once
// ================================================ // ЖУРНАЛ ПЛАТЫ: КОЛЬЦО ЗАПИСЕЙ
// Чистый C++ без Arduino - поэтому проверяется тестами на компьютере (test/test_log).
// Записи по 8 байт идут по кругу: новая затирает самую старую. Номер записи (seq) растёт всегда,
// запись seq лежит в e[seq % N] - так программа забирает журнал кусками и ничего не пропускает и не повторяет.
//
// Кольцо лежит в памяти, которую перезагрузка не очищает (Log.cpp): после сбоя, сторожевого таймера или
// перезагрузки из программы видно, что было до неё. После включения питания там мусор - его отличает check.
#include <stdint.h>
#include <string.h>

struct LogEntry {
  uint32_t ms;   // millis() с последнего включения
  uint8_t ev;    // что случилось (LogEv в Log.h)
  uint8_t a;     // подробности - смысл у каждого события свой
  uint16_t b;
};

template <uint16_t N>
struct LogRing {
  static_assert((N & (N - 1)) == 0, "N - степень двойки: seq % N считается быстро и не ломается при переполнении seq");
  static const uint32_t MAGIC = 0x4C4F4731u ^ N;   // "LOG1" и размер: другой размер кольца - другой журнал

  uint32_t magic;
  uint32_t boots;   // сколько раз плата включалась или перезагружалась, пока журнал жив
  uint32_t check;   // ~(magic ^ boots): это наш журнал, а не мусор после включения питания
  uint32_t seq;     // номер следующей записи. В check не входит: сбой посреди записи стоит одной записи, а не журнала
  LogEntry e[N];

  bool valid() const { return magic == MAGIC && check == ~(magic ^ boots); }

  // Плата включилась: свой журнал - продолжить, чужой или испорченный - начать заново
  void begin() {
    if (!valid()) {
      memset(this, 0, sizeof(*this));
      magic = MAGIC;
    }
    boots++;
    check = ~(magic ^ boots);
  }

  void push(uint32_t ms, uint8_t ev, uint8_t a, uint16_t b) {
    LogEntry& x = e[seq % N];
    x.ms = ms;
    x.ev = ev;
    x.a = a;
    x.b = b;
    seq++;                                     // номер растёт после записи: сбой посередине - запись просто не видна
  }

  uint32_t first() const { return seq > N ? seq - N : 0; }   // самая старая запись, которая ещё есть

  // Записи начиная с from, не больше max. Старше first их уже нет - тогда from сдвигается на first.
  // Возвращает, сколько положено в out
  uint16_t read(uint32_t& from, LogEntry* out, uint16_t max) const {
    if (from < first()) from = first();
    uint16_t n = 0;
    for (uint32_t s = from; s < seq && n < max; s++) out[n++] = e[s % N];
    return n;
  }
};
