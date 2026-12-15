// Тесты кольца журнала платы (src/LogRing.h) на компьютере, без платы: pio test -e native
#include <unity.h>
#include "LogRing.h"

void setUp() {}
void tearDown() {}

typedef LogRing<8> Ring;   // маленькое кольцо - легко проверить, как оно заворачивается

// после включения питания в памяти мусор: журнал начинается заново, первое включение - номер 1
void test_garbage_is_reset() {
  static Ring r;
  memset(&r, 0xA5, sizeof(r));
  TEST_ASSERT_FALSE(r.valid());
  r.begin();
  TEST_ASSERT_TRUE(r.valid());
  TEST_ASSERT_EQUAL_UINT32(1, r.boots);
  TEST_ASSERT_EQUAL_UINT32(0, r.seq);
}

// перезагрузка: свой журнал продолжается, номер включения растёт, записи на месте
void test_reboot_keeps_log() {
  static Ring r;
  memset(&r, 0, sizeof(r));
  r.begin();
  r.push(10, 1, 2, 3);
  r.push(20, 4, 5, 6);
  r.begin();
  TEST_ASSERT_EQUAL_UINT32(2, r.boots);
  TEST_ASSERT_EQUAL_UINT32(2, r.seq);
  LogEntry out[4];
  uint32_t from = 0;
  TEST_ASSERT_EQUAL_UINT16(2, r.read(from, out, 4));
  TEST_ASSERT_EQUAL_UINT32(20, out[1].ms);
  TEST_ASSERT_EQUAL_UINT8(4, out[1].ev);
  TEST_ASSERT_EQUAL_UINT16(6, out[1].b);
}

// другой размер кольца (новая прошивка) - другой журнал, его не читаем как свой
void test_other_size_is_not_ours() {
  static LogRing<16> big;
  memset(&big, 0, sizeof(big));
  big.begin();
  big.push(1, 1, 1, 1);
  Ring* small = reinterpret_cast<Ring*>(&big);
  TEST_ASSERT_FALSE(small->valid());
}

// кольцо заворачивается: остаются последние N, старые номера сдвигаются на первую оставшуюся
void test_wraps_and_reads_in_chunks() {
  static Ring r;
  memset(&r, 0, sizeof(r));
  r.begin();
  for (uint32_t i = 0; i < 13; i++) r.push(i * 100, 1, (uint8_t)i, 0);
  TEST_ASSERT_EQUAL_UINT32(5, r.first());   // 13 записей, помещается 8: 5..12

  LogEntry out[3];
  uint32_t from = 0;                         // просили с самого начала - отдаём с первой оставшейся
  TEST_ASSERT_EQUAL_UINT16(3, r.read(from, out, 3));
  TEST_ASSERT_EQUAL_UINT32(5, from);
  TEST_ASSERT_EQUAL_UINT8(5, out[0].a);
  TEST_ASSERT_EQUAL_UINT8(7, out[2].a);

  from = 11;                                 // хвост: меньше, чем просили
  TEST_ASSERT_EQUAL_UINT16(2, r.read(from, out, 3));
  TEST_ASSERT_EQUAL_UINT8(12, out[1].a);
  from = 13;                                 // всё прочитано
  TEST_ASSERT_EQUAL_UINT16(0, r.read(from, out, 3));
}

int main() {
  UNITY_BEGIN();
  RUN_TEST(test_garbage_is_reset);
  RUN_TEST(test_reboot_keeps_log);
  RUN_TEST(test_other_size_is_not_ours);
  RUN_TEST(test_wraps_and_reads_in_chunks);
  return UNITY_END();
}
