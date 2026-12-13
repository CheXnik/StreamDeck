// Тесты кнопки (src/Keys.h) на компьютере, без платы: pio test -e native
#include <unity.h>
#include "Keys.h"

static const uint16_t DB = 30;      // антидребезг, мс
static const uint16_t HOLD = 600;   // удержание, мс

void setUp() {}
void tearDown() {}

// нажатие засчитывается сразу, дребезг контактов не даёт лишних событий
void test_press_is_immediate_and_debounced() {
    Key k;
    TEST_ASSERT_EQUAL(KE_DOWN, k.tick(true, 1000, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(false, 1002, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 1005, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(false, 1020, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 1040, DB, HOLD));   // дребезг кончился, кнопка всё ещё нажата
    TEST_ASSERT_TRUE(k.down());
}

// отпускание: сколько держали, без удержания; дребезг при отпускании тоже гасится
void test_release_reports_duration() {
    Key k;
    k.tick(true, 1000, DB, HOLD);
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 1200, DB, HOLD));
    TEST_ASSERT_EQUAL_UINT32(200, k.duration());
    TEST_ASSERT_FALSE(k.held());
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 1205, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(false, 1215, DB, HOLD));
    TEST_ASSERT_FALSE(k.down());
}

// удержание приходит один раз, ровно через HOLD после нажатия
void test_hold_once() {
    Key k;
    k.tick(true, 1000, DB, HOLD);
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 1599, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_HOLD, k.tick(true, 1600, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 2500, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 3000, DB, HOLD));
    TEST_ASSERT_TRUE(k.held());
    TEST_ASSERT_EQUAL_UINT32(2000, k.duration());
}

// новое нажатие начинается без удержания
void test_next_press_resets_hold() {
    Key k;
    k.tick(true, 1000, DB, HOLD);
    k.tick(true, 1700, DB, HOLD);
    k.tick(false, 1800, DB, HOLD);
    TEST_ASSERT_EQUAL(KE_DOWN, k.tick(true, 1900, DB, HOLD));
    TEST_ASSERT_FALSE(k.held());
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 2000, DB, HOLD));
    TEST_ASSERT_FALSE(k.held());
}

// holdMs = 0 - удержание не отслеживается
void test_hold_disabled() {
    Key k;
    k.tick(true, 1000, DB, 0);
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, 9000, DB, 0));
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 9100, DB, 0));
    TEST_ASSERT_FALSE(k.held());
}

// быстрые нажатия подряд (двойное) не теряются, если между ними больше антидребезга
void test_fast_double_press() {
    Key k;
    TEST_ASSERT_EQUAL(KE_DOWN, k.tick(true, 1000, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 1060, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_DOWN, k.tick(true, 1100, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, 1150, DB, HOLD));
}

// переполнение millis() (раз в 49 дней) ничего не ломает
void test_millis_overflow() {
    Key k;
    uint32_t t = 0xFFFFFF00u;
    TEST_ASSERT_EQUAL(KE_DOWN, k.tick(true, t, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_NONE, k.tick(true, t + 300, DB, HOLD));   // уже после переполнения
    TEST_ASSERT_EQUAL(KE_HOLD, k.tick(true, t + 600, DB, HOLD));
    TEST_ASSERT_EQUAL(KE_UP, k.tick(false, t + 700, DB, HOLD));
    TEST_ASSERT_EQUAL_UINT32(700, k.duration());
}

int main() {
    UNITY_BEGIN();
    RUN_TEST(test_press_is_immediate_and_debounced);
    RUN_TEST(test_release_reports_duration);
    RUN_TEST(test_hold_once);
    RUN_TEST(test_next_press_resets_hold);
    RUN_TEST(test_hold_disabled);
    RUN_TEST(test_fast_double_press);
    RUN_TEST(test_millis_overflow);
    return UNITY_END();
}
