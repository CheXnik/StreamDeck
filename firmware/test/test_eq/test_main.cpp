// Тесты выравнивания яркости цветов (src/ColorEq.h) на компьютере, без платы: pio test -e native
#include <unity.h>
#include "ColorEq.h"

void setUp() {}
void tearDown() {}

static void check(uint8_t r, uint8_t g, uint8_t b, uint8_t amount, uint8_t wr, uint8_t wg, uint8_t wb) {
    uint8_t c[3] = {r, g, b};
    colorEq(c, amount);
    uint8_t want[3] = {wr, wg, wb};
    TEST_ASSERT_EQUAL_UINT8_ARRAY(want, c, 3);
}

// чистые цвета (горит один канал) не меняются
void test_pure_colors_unchanged() {
    check(0, 0, 255, 100, 0, 0, 255);
    check(255, 0, 0, 100, 255, 0, 0);
    check(0, 255, 0, 100, 0, 255, 0);
}

// полное выравнивание: сумма каналов = самый яркий канал
void test_full_equalization() {
    check(255, 255, 255, 100, 85, 85, 85);     // белый - втрое тусклее
    check(255, 255, 0, 100, 128, 128, 0);      // жёлтый - вдвое
    check(255, 128, 0, 100, 170, 85, 0);       // оранжевый - в полтора раза
}

// 0 % - как есть; частичное - между «как есть» и полным
void test_amount() {
    check(255, 255, 255, 0, 255, 255, 255);
    check(255, 255, 255, 80, 119, 119, 119);   // k = 1 - 0.8 * 2/3
    check(255, 255, 255, 50, 170, 170, 170);   // k = 1 - 0.5 * 2/3
    check(255, 255, 255, 200, 85, 85, 85);     // больше 100 % - как 100
}

// множитель зависит от оттенка, а не от яркости: тусклый белый приглушается так же, синий не трогается
void test_dim_colors_keep_ratio() {
    check(40, 40, 40, 100, 13, 13, 13);
    check(0, 0, 40, 100, 0, 0, 40);
    check(0, 0, 0, 100, 0, 0, 0);
}

int main() {
    UNITY_BEGIN();
    RUN_TEST(test_pure_colors_unchanged);
    RUN_TEST(test_full_equalization);
    RUN_TEST(test_amount);
    RUN_TEST(test_dim_colors_keep_ratio);
    return UNITY_END();
}
