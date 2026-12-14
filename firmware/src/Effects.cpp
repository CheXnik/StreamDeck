#include "Effects.h"

static const uint16_t IDLE_MS = 3000;   // период волны ожидания
static const uint8_t DOT_DIM = 40;      // яркость точек остальных страниц, 0..255
static const int32_t TAIL = 2;          // хвост бегущего огонька, светодиодов
static const int32_t ONE = 256;         // один светодиод в долях: огоньки двигаются плавно, а не прыжками

// ================================================ // JSON
uint32_t colorToJson(const CRGB& c) {
  return ((uint32_t)c.r << 16) | ((uint32_t)c.g << 8) | c.b;
}

void colorFromJson(JsonVariantConst v, CRGB& c) {
  if (!v.isNull()) c = CRGB(v.as<uint32_t>() & 0xFFFFFF);
}

static int readNum(JsonObjectConst o, const char* key, int def, int lo, int hi) {
  int v = o[key] | def;
  return constrain(v, lo, hi);
}

// "c": 0xRRGGBB (второй цвет чёрный) или [цвет 1, цвет 2]
void ledFromJson(Led& l, JsonObjectConst o) {
  l = Led();
  if (o.isNull()) return;
  JsonVariantConst c = o["c"];
  if (c.is<JsonArrayConst>()) {
    for (uint8_t i = 0; i < 2 && i < c.size(); i++) colorFromJson(c[i], l.c[i]);
  } else {
    colorFromJson(c, l.c[0]);
  }
  l.pattern = readNum(o, "pat", l.pattern, 0, P_COUNT - 1);
  l.periodMs = readNum(o, "ms", l.periodMs, 50, 10000);
}


// ================================================ // ОТРИСОВКА
void drawLeds(CRGB* leds, const Led* src, uint32_t now) {
  for (uint8_t i = 0; i < NUM_LEDS; i++) {
    const Led& l = src[i];
    uint16_t ms = l.periodMs;
    uint32_t t = now % ms;                                  // время внутри периода: у одинаковых периодов фаза общая
    CRGB col;
    switch (l.pattern) {
      case P_BLINK:   col = t < ms / 2 ? l.c[0] : l.c[1]; break;
      case P_BREATHE: col = blend(l.c[1], l.c[0], cubicwave8(t * 256 / ms)); break;
      case P_STROBE:  col = t < max<uint32_t>(ms / 10, 20) ? l.c[0] : l.c[1]; break;
      case P_RUN: {                                         // голова огонька за период пробегает всю ленту по кругу
        int32_t head = (int32_t)(t * NUM_LEDS * ONE / ms);
        int32_t d = (head - i * ONE + NUM_LEDS * ONE) % (NUM_LEDS * ONE);   // насколько светодиод позади головы
        col = blend(l.c[1], l.c[0], d < TAIL * ONE ? 255 - d / TAIL : 0);
        break;
      }
      default:        col = l.c[0];
    }
    leds[i] = col;
  }
}

void drawPage(CRGB* leds, uint8_t page, uint8_t pages, const CRGB* colors) {
  fill_solid(leds, NUM_LEDS, CRGB::Black);
  if (pages < 2) return;                                  // страница одна - листать нечего, лента тёмная
  for (uint8_t i = 0; i < NUM_LEDS && i < pages; i++) {   // по точке на страницу, каждая своим цветом
    leds[i] = colors[i];
    leds[i].nscale8_video(DOT_DIM);
  }
  leds[page % NUM_LEDS] = colors[page];                   // страниц больше, чем светодиодов - точки идут по кругу
}

void drawIdle(CRGB* leds, CRGB color, uint32_t now) {
  uint8_t t = (now % IDLE_MS) * 256 / IDLE_MS;
  for (uint8_t i = 0; i < NUM_LEDS; i++) {
    CRGB c = color;
    c.nscale8(cubicwave8(t - i * 128 / NUM_LEDS));        // волна бежит вдоль ленты
    leds[i] = c;
  }
}

// Кнопки на корпусе: [1][2][3] / [4][5][6]. Столбец кнопки -> место на ленте: левый край, середина, правый край
static int32_t keyPlace(uint8_t key) {
  int32_t col = (key - 1) % 3;
  return col * (NUM_LEDS - 1) * ONE / 2;
}

void drawPress(CRGB* leds, uint8_t fx, CRGB color, uint16_t ms, uint32_t t, uint8_t key) {
  int32_t fade = 255 - (int32_t)(t * 255 / ms);           // сила эффекта: от 255 в момент нажатия к 0
  for (uint8_t i = 0; i < NUM_LEDS; i++) {
    int32_t k = 0;                                        // сила на этом светодиоде, 0..255
    switch (fx) {
      case PF_FLASH:
        k = fade;
        break;
      case PF_RUN: {                                      // голова проходит ленту и уходит за край вместе с хвостом
        int32_t head = (int32_t)(t * (NUM_LEDS + TAIL) * ONE / ms);
        int32_t d = head - i * ONE;                       // насколько светодиод позади головы
        if (d >= 0 && d < TAIL * ONE) k = 255 - d / TAIL;
        break;
      }
      case PF_WAVE: {                                     // фронт расходится от кнопки, затухая
        int32_t r = (int32_t)(t * NUM_LEDS * ONE / ms);   // радиус фронта
        int32_t d = abs(abs(i * ONE - keyPlace(key)) - r);   // расстояние до фронта
        if (d < ONE) k = (ONE - 1 - d) * fade / 255;
        break;
      }
    }
    if (k > 0) leds[i] = blend(leds[i], color, k);
  }
}
