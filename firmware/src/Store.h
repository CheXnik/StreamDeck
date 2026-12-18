#pragma once
// ================================================ // НАСТРОЙКИ И ИХ ХРАНЕНИЕ
// Всё хранится в одном файле /config.json во флеше. Меняет их программа на компьютере (команда set).
// После изменения пишется не сразу, а через SAVE_DELAY_MS - если программа шлёт настройки пачкой, флеш пишется один раз.
#include <Arduino.h>
#include <ArduinoJson.h>
#include <FastLED.h>
#include "config.hpp"

struct Settings {
  uint8_t bright = STRIP_BRIGHTNESS;  // общая яркость
  uint8_t wb[3] = {255, 255, 255};    // баланс белого: множители R, G, B
  uint8_t eq = COLOR_EQ;              // выравнивание яркости цветов, 0..100 %
  bool reversed = false;              // лента подключена с другого края - развернуть
  uint8_t pages = PAGES;              // сколько страниц, 1..MAX_PAGES
  uint8_t menuKey = MENU_KEY;         // кнопка меню 1..NUM_KEYS, 0 = нет
  uint16_t holdMs = HOLD_MS;          // удержание кнопки, мс
  uint16_t pageMs = PAGE_SHOW_MS;     // сколько показывать номер страницы после переключения, мс (0 = не показывать)
  bool idle = true;                   // волна, пока программа не подключена (false - лента тёмная)
  CRGB idleColor = CRGB(0x0040FF);    // цвет волны
  CRGB pageColor[MAX_PAGES];          // цвет каждой страницы (по умолчанию - по кругу радуги, см. settingsDefault)
  uint8_t pressFx = PRESS_FX;         // эффект нажатия (PressFx), 0 - нет
  CRGB pressColor = CRGB(PRESS_COLOR);
  uint16_t pressMs = PRESS_MS;
  uint16_t sleepSec = SLEEP_SEC;      // столько секунд без программы - уснуть (sleepTick)
};

extern Settings cfg;

void storeLoad();
void storeChanged();                  // что-то поменяли - сохранить чуть позже
void storeTick();
void storeSaveNow();
void storeFlush();                    // есть несохранённое - записать сейчас (перед сном), иначе флеш не трогать

void settingsDefault();
void settingsToJson(JsonObject o);
void settingsFromJson(JsonObjectConst o);   // берёт только присланные поля
