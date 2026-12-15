// ================================================ // ИМПОРТЫ
#include "config.hpp"
#include <FastLED.h>                         // только математика цветов (CRGB, смешивание, лимит тока)
#include <LittleFS.h>
#include <driver/rmt.h>                      // вывод на ленту (см. «ВЫВОД НА ЛЕНТУ»)
#include <soc/soc_caps.h>                    // размер памяти RMT
#include <esp_sleep.h>                       // сон (см. «СОН»)
#include <driver/gpio.h>
#include <hal/usb_serial_jtag_ll.h>          // уйти из USB на время сна
#include "App.h"
#include "ColorEq.h"
#include "Effects.h"
#include "Keys.h"
#include "Store.h"
#include "HostLink.h"
#include "BtKeyboard.h"
#include "Log.h"
#include "Stamp.h"


CRGB leds[NUM_LEDS];                         // Кадр рисуется сюда, потом уходит на ленту в showLeds()
Led hostLeds[NUM_LEDS];
bool hostLedsOn = false;

const uint32_t FRAME_US = 1000000UL / FPS;   // Период кадра в мкс
uint32_t lastFrame = 0;


// ================================================ // СТРАНИЦЫ (МЕНЮ)
// Кнопка меню (cfg.menuKey) листает страницы прямо на плате: номер страницы на ленте виден сразу,
// даже если программа на компьютере задумалась или не запущена. Программа получает событие page,
// а в каждом событии кнопки - страницу, на которой нажали, и по ней выбирает бинд.
//   нажать и отпустить - следующая страница (после последней - первая)
//   удержать (cfg.holdMs) - первая страница
// Кнопка меню программе как кнопка не приходит. cfg.menuKey = 0 - кнопки меню нет: все кнопки уходят
// программе, и страницы она листает сама (команда page) - так меню можно повесить на любую кнопку или убрать.
uint8_t page = 0;
uint32_t pageAt = 0;                         // когда переключили страницу (0 - номер уже не показываем)

uint8_t appPage() {
  return page;
}

void appSetPage(uint8_t p) {
  page = p < cfg.pages ? p : cfg.pages - 1;
  pageAt = stamp();
  logEv(LG_PAGE, page);
  hostPage();
}

void onMenuKey(KeyEvent e, const Key& key) {
  if (e == KE_HOLD) appSetPage(0);
  else if (e == KE_UP && !key.held()) appSetPage((page + 1) % cfg.pages);
}


// ================================================ // КНОПКИ
// Замкнутая кнопка тянет пин к GND: LOW = нажата
const uint8_t keyPins[NUM_KEYS] = KEY_PINS;
Key keys[NUM_KEYS];

void keysTick() {
  uint32_t ms = millis();
  for (uint8_t i = 0; i < NUM_KEYS; i++) {
    KeyEvent e = keys[i].tick(digitalRead(keyPins[i]) == LOW, ms, DEBOUNCE_MS, cfg.holdMs);
    if (e == KE_NONE) continue;
    uint8_t num = i + 1;                     // кнопки нумеруются с 1, как на корпусе
    logEv(LG_KEY, num, e);
    if (e == KE_DOWN) appPressFx(num);       // эффект нажатия - на любую кнопку, и на меню тоже
    if (num == cfg.menuKey) onMenuKey(e, keys[i]);
    else hostKey(num, e, keys[i]);
  }
}


// ================================================ // ЭФФЕКТ НАЖАТИЯ
// Рисует плата сама: срабатывает мгновенно и без программы на компьютере. Новое нажатие начинает эффект заново
uint32_t pressAt = 0;                        // когда нажали (0 - эффекта нет)
uint8_t pressKey = 1;

void appPressFx(uint8_t key) {
  if (!cfg.pressFx) return;
  pressAt = stamp();
  pressKey = key;
}


// ================================================ // КАРТИНКА
void render(uint32_t now) {
  bool host = hostConnected();
  if (!host) hostLedsOn = false;             // программа пропала - её картинку не держим
  if (pageAt && now - pageAt >= cfg.pageMs) pageAt = 0;

  uint8_t show;                              // что показываем - для журнала (LG_SHOW): 3 - синяя волна ожидания
  if (pageAt || (host && !hostLedsOn)) {
    show = 1;
    drawPage(leds, page, cfg.pages, cfg.pageColor);
  } else if (hostLedsOn) {
    show = 2;
    drawLeds(leds, hostLeds, now);
  } else if (cfg.idle) {
    show = 3;
    drawIdle(leds, cfg.idleColor, now);
  } else {
    show = 4;
    fill_solid(leds, NUM_LEDS, CRGB::Black);
  }
  static uint8_t shown = 0;
  if (show != shown) logEv(LG_SHOW, show);
  shown = show;

  if (pressAt) {                             // эффект нажатия - поверх всего
    uint32_t t = now - pressAt;
    if (!cfg.pressFx || t >= cfg.pressMs) pressAt = 0;
    else drawPress(leds, cfg.pressFx, cfg.pressColor, cfg.pressMs, t, pressKey);
  }
}


// ================================================ // ВЫВОД НА ЛЕНТУ
// Сигнал формирует периферия RMT. Весь кадр (24 бита на светодиод) кладётся в память RMT целиком, до начала
// отправки: подкачивать его по прерываниям не нужно, и ни USB, ни запись во флеш не исказят кадр посреди отправки.
// Кадр уходит на ленту, только если изменился: неподвижная картинка не передаётся заново 100 раз в секунду.
//
// Тайминги WS2812B: «0» - 0.3 мкс высокий + 0.9 низкий, «1» - 0.8 + 0.4. «0» короче, чем у многих библиотек (0.4):
// у новых WS2812B (V5) он не длиннее 0.38 мкс, а слишком длинный «0» лента читает как «1» - и вспыхивает белым.
// Пауза между кадрами (сброс ленты, нужно > 0.3 мс) получается сама: кадры идут не чаще FPS.
//
// Драйвер RMT - старый, из driver/rmt.h: его же тянет в прошивку FastLED, а старый и новый драйверы
// в одной прошивке не уживаются - плата падает при старте (rmtInit/rmtWrite из ядра - новый драйвер).
static const rmt_channel_t RMT_CH = RMT_CHANNEL_0;
static const uint8_t RMT_DIV = 4;            // 80 МГц / 4: такт RMT 50 нс
static const uint16_t STRIP_BITS = NUM_LEDS * 24;
// столько блоков памяти RMT вмещает весь кадр и метку конца (на ESP32-C3 блок - 48 импульсов, у канала 0 их до 4)
static const int RMT_BLOCKS = min((STRIP_BITS + SOC_RMT_MEM_WORDS_PER_CHANNEL) / SOC_RMT_MEM_WORDS_PER_CHANNEL, SOC_RMT_CHANNELS_PER_GROUP);

rmt_item32_t stripBits[STRIP_BITS];          // кадр импульсами RMT
uint8_t stripSent[NUM_LEDS * 3];             // что сейчас на ленте: байты в порядке ленты
bool stripOk = false;                        // stripSent правда на ленте (false - отправить кадр, даже если он не менялся)

static rmt_item32_t pulse(uint16_t highNs, uint16_t lowNs) {
  rmt_item32_t p;
  p.level0 = 1;
  p.duration0 = highNs / 50;
  p.level1 = 0;
  p.duration1 = lowNs / 50;
  return p;
}

void stripBegin() {
  rmt_config_t c = RMT_DEFAULT_CONFIG_TX((gpio_num_t)LED_PIN, RMT_CH);   // в паузах на линии низкий уровень
  c.clk_div = RMT_DIV;
  c.mem_block_num = RMT_BLOCKS;
  if (rmt_config(&c) != ESP_OK) {            // не дали столько памяти - лента всё равно заработает, с подкачкой по прерываниям
    c.mem_block_num = 1;
    rmt_config(&c);
  }
  rmt_driver_install(RMT_CH, 0, 0);
}

// Выравнивание цветов, общая яркость, лимит тока и баланс белого
void showLeds() {
  CRGB frame[NUM_LEDS];                      // выравнивание - первым: лимит тока считается по тому, что правда загорится
  for (uint8_t i = 0; i < NUM_LEDS; i++) {
    frame[i] = leds[i];
    colorEq(frame[i].raw, cfg.eq);
  }
  uint8_t bri = cfg.bright;
  if (CURRENT_LIMIT > 0) bri = calculate_max_brightness_for_power_vmA(frame, NUM_LEDS, bri, 5, CURRENT_LIMIT);
  CRGB k(cfg.wb[0], cfg.wb[1], cfg.wb[2]);   // приглушает слишком яркие каналы конкретной ленты, чтобы белый был белым
  k.nscale8(bri);
  uint8_t out[NUM_LEDS * 3];
  for (uint8_t i = 0; i < NUM_LEDS; i++) {
    uint8_t pos = cfg.reversed ? NUM_LEDS - 1 - i : i;
    CRGB c(scale8(frame[i].r, k.r), scale8(frame[i].g, k.g), scale8(frame[i].b, k.b));
    out[pos * 3 + 0] = c.raw[RGB_BYTE0(COLOR_ORDER)];
    out[pos * 3 + 1] = c.raw[RGB_BYTE1(COLOR_ORDER)];
    out[pos * 3 + 2] = c.raw[RGB_BYTE2(COLOR_ORDER)];
  }
  if (stripOk && !memcmp(out, stripSent, sizeof(out))) return;   // на ленте уже это

  static const rmt_item32_t ZERO = pulse(300, 900), ONE = pulse(800, 400);
  rmt_item32_t* p = stripBits;
  for (uint8_t b : out) {
    for (uint8_t m = 0x80; m; m >>= 1) *p++ = (b & m) ? ONE : ZERO;
  }
  stripOk = rmt_write_items(RMT_CH, stripBits, STRIP_BITS, true) == ESP_OK;   // ждёт 0.15 мс, пока кадр уйдёт
  memcpy(stripSent, out, sizeof(out));
}


// ================================================ // СОН
// Программы нет SLEEP_MS подряд и кнопки не трогают (программа не запущена, компьютер спит или выключен, а USB
// по-прежнему даёт питание) - плата засыпает: лента гаснет, Bluetooth выключается, плата уходит из USB
// (порт пропадает, как будто её выдернули), процессор спит. Будит любая кнопка. Проснувшись, плата
// перезагружается: снова появляется в USB и Bluetooth, программа подключается к ней сама.
// Нажатие, которым будят, только будит: программе оно не приходит, страницу не листает.
//
// Этот сон лёгкий, а не глубокий: из глубокого ESP32-C3 будят только GPIO0..5, а кнопка 6 - на GPIO6. Ток это почти
// не меняет: погашенные WS2812B всё равно берут около 1 мА каждый, а красный светодиод питания на плате
// горит всегда - это железо, прошивкой не выключить.
//
// Глубокий сон - только по команде программы (sleep, кнопка «Усыпить плату»): человек сам решил, что плата
// не нужна. Выключено всё, кроме часов RTC и пинов, которые будят: процессор, память, USB, Bluetooth.
// Будят кнопки 1..5, кнопка 6 - нет. Просыпается плата с нуля, как при включении (esp_reset_reason - 8).
// Журнал платы такой сон не переживает: оперативная память в нём обесточена.
uint32_t awakeAt = 0;                        // когда последний раз была причина не спать (0 - включение)

static bool anyKeyDown() {
  for (uint8_t pin : keyPins) {
    if (digitalRead(pin) == LOW) return true;
  }
  return false;
}

// Ждать, пока все кнопки отпущены дольше DEBOUNCE_MS (дребезг - не отпускание). Не дольше 3 с - вдруг кнопка залипла
static void waitKeysUp() {
  uint32_t from = millis(), upAt = from;
  while (millis() - from < 3000) {
    if (anyKeyDown()) upAt = millis();
    else if (millis() - upAt >= DEBOUNCE_MS) break;
    delay(1);
  }
}

// Общее для обоих снов: сказать в порт, сохранить настройки, погасить ленту, выключить Bluetooth, уйти из USB.
// deep - для журнала (LG_SLEEP): 0 - лёгкий сон (нет программы), 1 - глубокий (команда программы)
static void sleepBegin(uint8_t deep) {
  logEv(LG_SLEEP, deep);
  hostSleep();
  delay(20);                                 // чтобы строка успела уйти в программу или монитор порта
  storeFlush();
  fill_solid(leds, NUM_LEDS, CRGB::Black);
  showLeds();
  kbEnd();

  // Уйти из USB: выключить подтяжку линии D+, по ней компьютер узнаёт, что устройство вставлено. Иначе спящая
  // плата числилась бы подключённой, а на открытие порта не отвечала бы
  usb_serial_jtag_pull_override_vals_t off = {};
  usb_serial_jtag_ll_phy_enable_pull_override(&off);
}

void sleepNow() {
  sleepBegin(0);

  // Ядро на время сна отключает все пины (CONFIG_ESP_SLEEP_GPIO_RESET_WORKAROUND), кроме тех, что настроены отдельно.
  // Кнопки во сне остаются входами с подтяжкой: нажатая тянет пин к GND и будит.
  for (uint8_t pin : keyPins) {
    gpio_wakeup_enable((gpio_num_t)pin, GPIO_INTR_LOW_LEVEL);
    gpio_sleep_sel_dis((gpio_num_t)pin);
  }
  esp_sleep_enable_gpio_wakeup();
  // Данные ленты прижаты к GND: висящий в воздухе вход ленты мог бы поймать помеху и зажечь светодиоды
  gpio_sleep_set_direction((gpio_num_t)LED_PIN, GPIO_MODE_DISABLE);
  gpio_sleep_set_pull_mode((gpio_num_t)LED_PIN, GPIO_PULLDOWN_ONLY);
  gpio_sleep_sel_en((gpio_num_t)LED_PIN);

  uint32_t sleptAt = millis();
  esp_light_sleep_start();                   // спим до нажатия
  logEv(LG_WAKE, 0, logMs((millis() - sleptAt) / 1000));

  // Будящее нажатие должно отпустить: иначе после перезагрузки оно пришло бы программе, а кнопка меню перелистнула бы страницу
  waitKeysUp();
  usb_serial_jtag_ll_phy_disable_pull_override();   // вернуться в USB
  ESP.restart();
}

void appDeepSleep() {
  sleepBegin(1);
  waitKeysUp();                              // зажатая кнопка разбудила бы сразу

  // Будят кнопки на GPIO0..5 (низкий уровень, любая из них). Подтяжку к питанию на время сна ядро включает
  // им само (CONFIG_ESP_SLEEP_GPIO_ENABLE_INTERNAL_RESISTORS) и держит её через RTC
  uint64_t wake = 0;
  for (uint8_t pin : keyPins) {
    if (esp_sleep_is_valid_wakeup_gpio((gpio_num_t)pin)) wake |= 1ULL << pin;
  }
  esp_deep_sleep_enable_gpio_wakeup(wake, ESP_GPIO_WAKEUP_GPIO_LOW);

  // Данные ленты - выход с низким уровнем, удержанный на весь сон: висящий в воздухе вход ленты мог бы поймать
  // помеху и зажечь светодиоды. Остальные цифровые пины ядро перед сном отключает само (раз удержание включено).
  // Отпускает удержание setup() после пробуждения - sleepRelease()
  rmt_driver_uninstall(RMT_CH);
  gpio_set_level((gpio_num_t)LED_PIN, 0);
  gpio_set_direction((gpio_num_t)LED_PIN, GPIO_MODE_OUTPUT);
  gpio_hold_en((gpio_num_t)LED_PIN);
  gpio_deep_sleep_hold_en();

  esp_deep_sleep_start();                    // дальше - только перезагрузка по кнопке
}

// После глубокого сна пины остаются удержанными (данные ленты - низким уровнем, кнопки - входами с подтяжкой):
// отпустить, иначе лента не заработает. После обычного включения удержаний нет - вызов ничего не меняет
static void sleepRelease() {
  gpio_deep_sleep_hold_dis();
  gpio_hold_dis((gpio_num_t)LED_PIN);
  for (uint8_t pin : keyPins) gpio_hold_dis((gpio_num_t)pin);
}

// Причина не спать: программа на связи или кнопку держат. Отпустили - отсчёт SLEEP_MS заново
void sleepTick() {
  if (!SLEEP_MS) return;
  uint32_t ms = millis();
  bool busy = hostConnected();
  for (const Key& k : keys) busy |= k.down();
  if (busy) awakeAt = ms;
  else if (ms - awakeAt >= SLEEP_MS) sleepNow();
}


void setup() {
  logBegin();                                // журнал платы - первым: в нём причина, по которой плата перезагрузилась
  sleepRelease();                            // до настройки пинов: удержанные после глубокого сна не настроятся
  for (uint8_t i = 0; i < NUM_KEYS; i++) pinMode(keyPins[i], INPUT_PULLUP);
  // Разбудили из глубокого сна: будящее нажатие только будит, как после лёгкого сна (там ждёт sleepNow)
  if (esp_reset_reason() == ESP_RST_DEEPSLEEP) waitKeysUp();

  stripBegin();
  showLeds();                                // погасить ленту: кадр пока чёрный

  LittleFS.begin(true);                      // true - на новой плате раздел пустой: отформатировать
  storeLoad();                               // настройки из флеша (или стандартные)

  kbBegin();                                 // Bluetooth-клавиатура: ждёт, когда компьютер подключится
  hostBegin();                               // USB-порт для программы на компьютере

  lastFrame = micros();
}


// Часть цикла шла дольше LOG_SLOW_MS - в журнал (LG_SLOW): так видно, где и насколько плата подвисала
static void slow(uint8_t where, uint32_t since) {
  uint32_t ms = millis() - since;
  if (ms >= LOG_SLOW_MS) logEv(LG_SLOW, where, logMs(ms));
}

void loop() {
  static uint32_t loopEnd = 0;
  uint32_t t = millis();
  if (loopEnd) slow(0, loopEnd);             // между циклами: процессор был занят другим (Bluetooth)
  hostTick();                                // команды от программы по USB
  slow(1, t);
  t = millis();
  keysTick();                                // кнопки -> программе, кнопка меню -> страницы
  slow(2, t);
  storeTick();                               // отложенное сохранение настроек (своя запись LG_SAVE с длительностью)
  t = millis();
  sleepTick();                               // долго нет программы - уснуть до нажатия
  slow(4, t);

  uint32_t now = micros();
  if (now - lastFrame >= FRAME_US) {         // ровно FPS кадров в секунду
    lastFrame += FRAME_US;
    if (now - lastFrame >= FRAME_US) lastFrame = now;   // отстали -> не догоняем пачкой кадров
    t = millis();
    render(millis());
    showLeds();
    slow(5, t);
  }
  loopEnd = millis();
}
