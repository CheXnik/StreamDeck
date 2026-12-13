#pragma once
// ================================================ // ЭФФЕКТЫ
// Что показывает лента (по порядку важности):
//  - Эффект нажатия (если включён, cfg.pressFx) - поверх всего, на cfg.pressMs после нажатия любой кнопки.
//  - Сразу после переключения страницы, cfg.pageMs - номер страницы.
//  - Программа на компьютере задала светодиоды (команды leds / led) - её картинка. Каждому светодиоду
//    задаются цвет и узор, а мигает/дышит он уже сам: программе не нужно постоянно слать кадры.
//  - Программа подключена, но светодиоды не задала - номер страницы.
//  - Программа не подключена - волна: плата ждёт программу.
// Номер страницы - точки, как на экране телефона: тусклые - сколько страниц, яркая - текущая.
#include <Arduino.h>
#include <FastLED.h>
#include <ArduinoJson.h>
#include "config.hpp"

// Узоры светодиода. c[0] - основной цвет, c[1] - второй (фон / вторая фаза)
enum Pattern : uint8_t {
  P_SOLID,     // горит
  P_BLINK,     // мигает: цвет 1 / цвет 2
  P_BREATHE,   // плавно дышит
  P_STROBE,    // короткая вспышка
  P_RUN,       // бегущие огни: огонёк с хвостом бежит по ленте слева направо, загораются светодиоды с этим узором
  P_COUNT
};

// Эффект нажатия кнопки
enum PressFx : uint8_t {
  PF_OFF,      // нет
  PF_FLASH,    // вся лента вспыхивает и гаснет
  PF_RUN,      // огонёк пробегает ленту слева направо
  PF_WAVE,     // волна расходится от кнопки: от её столбца на корпусе
  PF_COUNT
};

struct Led {
  CRGB c[2] = {CRGB::Black, CRGB::Black};
  uint8_t pattern = P_SOLID;
  uint16_t periodMs = 1000;      // период узора
};

uint32_t colorToJson(const CRGB& c);                     // цвет в JSON - число 0xRRGGBB
void colorFromJson(JsonVariantConst v, CRGB& c);         // нет в JSON - не трогает
void ledFromJson(Led& l, JsonObjectConst o);             // чего нет в JSON - по умолчанию

void drawLeds(CRGB* leds, const Led* src, uint32_t now);                     // картинка программы
void drawPage(CRGB* leds, uint8_t page, uint8_t pages, const CRGB* colors);  // номер страницы
void drawIdle(CRGB* leds, CRGB color, uint32_t now);                         // ожидание программы
// эффект нажатия поверх кадра: t - сколько прошло от нажатия (< ms), key - кнопка 1..NUM_KEYS
void drawPress(CRGB* leds, uint8_t fx, CRGB color, uint16_t ms, uint32_t t, uint8_t key);
