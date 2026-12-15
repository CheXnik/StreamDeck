// Тесты отметок времени (src/Stamp.h) на компьютере, без платы: pio test -e native
#include <unity.h>
#include "Stamp.h"

void setUp() {}
void tearDown() {}

static const uint32_t HOST_TIMEOUT_MS = 3000;
static bool connected(uint32_t last, uint32_t now) {   // как hostConnected() в прошивке
  return last && now - last < HOST_TIMEOUT_MS;
}

// старая идиома millis() | 1: на чётной миллисекунде отметка впереди - и «связь пропала» на ровном месте
void test_old_idiom_was_wrong() {
  uint32_t now = 632;
  TEST_ASSERT_FALSE(connected(now | 1, now));
}

// отметка не в будущем и не 0: в ту же миллисекунду прошло 0 мс, связь есть
void test_stamp_is_never_ahead() {
  const uint32_t moments[] = {631u, 632u, 1u, 4294967294u, 4294967295u};
  for (uint32_t now : moments) {
    uint32_t s = stampOf(now);
    TEST_ASSERT_NOT_EQUAL(0, s);
    TEST_ASSERT_EQUAL_UINT32(0, now - s);
    TEST_ASSERT_TRUE(connected(s, now));
    TEST_ASSERT_TRUE(connected(s, now + 2999));
    TEST_ASSERT_FALSE(connected(s, now + 3000));
  }
}

// самая первая миллисекунда после включения: отметка «на 1 мс раньше нуля»
void test_zero_is_one_ms_before() {
  uint32_t s = stampOf(0);
  TEST_ASSERT_NOT_EQUAL(0, s);
  TEST_ASSERT_EQUAL_UINT32(1, 0u - s);
  TEST_ASSERT_TRUE(connected(s, 0));
}

int main() {
  UNITY_BEGIN();
  RUN_TEST(test_old_idiom_was_wrong);
  RUN_TEST(test_stamp_is_never_ahead);
  RUN_TEST(test_zero_is_one_ms_before);
  return UNITY_END();
}
