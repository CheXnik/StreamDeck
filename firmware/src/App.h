#pragma once
// Что main.cpp даёт другим модулям
#include <FastLED.h>
#include "config.hpp"
#include "Effects.h"

extern CRGB leds[NUM_LEDS];     // текущий кадр (до общей яркости и баланса)
extern Led hostLeds[NUM_LEDS];  // картинка программы на компьютере (не сохраняется)
extern bool hostLedsOn;         // лентой управляет программа (иначе плата показывает номер страницы)

uint8_t appPage();              // текущая страница, с 0
void appSetPage(uint8_t p);     // перейти на страницу, показать её номер на ленте и сообщить программе
void appPressFx(uint8_t key);   // эффект нажатия кнопки key (1..NUM_KEYS), если он включён
void appSleep();                // уснуть до нажатия любой кнопки (команда sleep). Не возвращается: после сна - перезагрузка
