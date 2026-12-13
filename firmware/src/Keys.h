#pragma once
// ================================================ // КНОПКА
// Антидребезг и удержание одной кнопки. Чистый C++ без Arduino: на вход - нажата ли кнопка и время,
// на выход - событие. Поэтому проверяется тестами на компьютере (test/test_keys, pio test -e native).
//
// Нажатие засчитывается сразу по первому касанию контактов, без задержки. После каждого переключения
// кнопка debounceMs не слушается - дребезг контактов не превращается в лишние нажатия.
#include <stdint.h>

enum KeyEvent : uint8_t {
    KE_NONE,
    KE_DOWN,  // нажали
    KE_HOLD,  // держат дольше holdMs (один раз за нажатие)
    KE_UP,    // отпустили
};

class Key {
   public:
    // pressed - нажата ли кнопка сейчас, ms - текущее время. holdMs = 0 - удержание не отслеживать
    KeyEvent tick(bool pressed, uint32_t ms, uint16_t debounceMs, uint16_t holdMs) {
        if (pressed != _down) {
            if (ms - _changedMs < debounceMs) return KE_NONE;  // контакты ещё дребезжат после прошлого переключения
            _down = pressed;
            if (pressed) {
                _changedMs = ms;
                _held = false;
                return KE_DOWN;
            }
            _duration = ms - _changedMs;
            _changedMs = ms;
            return KE_UP;
        }
        if (_down && !_held && holdMs && ms - _changedMs >= holdMs) {
            _held = true;
            return KE_HOLD;
        }
        return KE_NONE;
    }

    bool down() const { return _down; }
    bool held() const { return _held; }              // в этом (или последнем) нажатии уже было удержание
    uint32_t duration() const { return _duration; }  // сколько держали последнее нажатие, мс (верно после KE_UP)

   private:
    bool _down = false;
    bool _held = false;
    uint32_t _changedMs = 0;  // когда кнопка последний раз переключилась
    uint32_t _duration = 0;
};
