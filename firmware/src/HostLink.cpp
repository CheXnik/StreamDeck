#include "HostLink.h"
#include <ArduinoJson.h>
#include <esp_app_desc.h>
#include <hal/usb_serial_jtag_ll.h>       // отправка прямо в FIFO порта (ОТПРАВКА)
#include "App.h"
#include "Effects.h"
#include "Store.h"
#include "BtKeyboard.h"
#include "Log.h"
#include "Stamp.h"

static char line[MAX_LINE + 1];         // строка, которая сейчас принимается
static uint16_t lineLen = 0;
static bool lineLong = false;           // строка не влезла в буфер - выбрасываем её до конца
static uint32_t lastRxMs = 0;           // когда пришло последнее сообщение (0 = ни одного)
static uint32_t rebootAt = 0;
static bool sleepAsked = false;        // программа велела уснуть (команда sleep): уснуть, дочитав команды
static char deviceId[13];               // уникальный id платы (MAC): по нему программа отличает одну плату от другой
static char buildId[FW_ID_BYTES * 2 + 1];   // сборка прошивки: по ней программа видит, та ли прошивка на плате

static const char* const EVENTS[] = {"", "down", "hold", "up"};   // по порядку KeyEvent


// ================================================ // ОТПРАВКА
// Строки уходят в USB не через Serial.write, а прямо в FIFO порта (64 байта), из loop(), по мере того как компьютер
// их забирает (txPump). Почему: ядро (HWCDC, Arduino-ESP32 3.1) отдаёт данные в USB из своего прерывания и только
// пока считает USB подключённым, а решает это по кадрам USB раз в тик FreeRTOS: три тика без нового кадра - «выдернули».
// Судя по всему, Bluetooth задерживает тики, потом они идут пачкой с одним и тем же кадром, и ядро на миг «теряло» USB: сообщение
// лежало в его буфере, пока программа не пришлёт что-нибудь, а плата не напишет следующее. Нажатия приходили
// в программу с опозданием до секунды (до её пинга), down и up - одной пачкой; началось вместе с Bluetooth-клавиатурой.
// Принимает строки по-прежнему Serial: в эту сторону ошибки нет
static uint8_t txq[TX_QUEUE];           // кольцо: что ещё не ушло в FIFO порта, целыми строками
static uint16_t txHead = 0, txLen = 0;
static uint32_t txStuck = 0;            // stamp(): с какого момента компьютер не забирает (0 - забирает)
static bool txCut = false;              // выброшенное могло оставить в FIFO начало строки: следующую начать с '\n'

static void txPump() {
  while (txLen) {
    if (!usb_serial_jtag_ll_txfifo_writable()) {
      // Компьютер не забирает (порт закрыт, программы нет): старое не копим - открыв порт, программа получила бы
      // давние нажатия. Начало строки могло остаться в FIFO - его отрежет '\n' перед следующей (программа его пропустит)
      if (!txStuck) txStuck = stamp();
      else if (millis() - txStuck >= TX_STALE_MS) { txLen = 0; txCut = true; txStuck = 0; }
      return;
    }
    txStuck = 0;
    // По 63 байта: неполный пакет уходит сразу, а полный (64) порт считает незаконченным и ждёт продолжения
    uint16_t n = txLen < 63 ? txLen : 63;
    if (n > TX_QUEUE - txHead) n = TX_QUEUE - txHead;   // до конца кольца, остальное - следующим пакетом
    int w = usb_serial_jtag_ll_write_txfifo(txq + txHead, n);
    if (w <= 0) return;
    usb_serial_jtag_ll_txfifo_flush();
    txHead = (txHead + w) % TX_QUEUE;
    txLen -= w;
  }
  txStuck = 0;
}

// Строка - целиком в очередь и сразу в порт, сколько влезет. Не влезла - выбросить целиком: компьютер не забирает,
// ждать нельзя - подвиснут кнопки и лента
static bool txPut(const String& s) {
  uint16_t len = s.length() + (txCut ? 1 : 0);
  if (len > TX_QUEUE - txLen) return false;
  auto put = [](uint8_t c) { txq[(txHead + txLen++) % TX_QUEUE] = c; };
  if (txCut) { put('\n'); txCut = false; }
  for (char c : s) put(c);
  txPump();
  return true;
}

static void send(JsonDocument& doc) {
  String s;
  serializeJson(doc, s);
  s += '\n';
  txPut(s);
}

// Длинная строка (кусок журнала): подождать места в очереди, но не дольше 100 мс - иначе она выбросилась бы
static void sendWait(JsonDocument& doc) {
  String s;
  serializeJson(doc, s);
  s += '\n';
  for (uint32_t t = millis(); s.length() + 1 > TX_QUEUE - txLen && millis() - t < 100;) { txPump(); delay(1); }
  txPut(s);
}

void hostFlush(uint32_t ms) {
  for (uint32_t t = millis(); (txLen || !usb_serial_jtag_ll_txfifo_writable()) && millis() - t < ms;) { txPump(); delay(1); }
}

static void sendError(const char* e, const char* cmd = nullptr) {
  JsonDocument doc;
  doc["t"] = "err";
  doc["e"] = e;
  if (cmd) doc["cmd"] = cmd;
  send(doc);
}

void hostState(uint8_t why) {
  logEv(LG_STATE, why);
  JsonDocument doc;
  doc["t"] = "state";
  doc["name"] = DEVICE_NAME;
  doc["id"] = (const char*)deviceId;
  doc["proto"] = PROTOCOL_VERSION;
  doc["fw"] = (const char*)buildId;
  doc["keys"] = NUM_KEYS;
  doc["leds"] = NUM_LEDS;
  doc["max"] = MAX_PAGES;
  doc["p"] = appPage();
  doc["bt"] = kbConnected();             // плата подключена к компьютеру как Bluetooth-клавиатура
  settingsToJson(doc["set"].to<JsonObject>());
  send(doc);
}

void hostKey(uint8_t num, KeyEvent e, const Key& key) {
  JsonDocument doc;
  doc["t"] = "key";
  doc["k"] = num;
  doc["e"] = EVENTS[e];
  doc["p"] = appPage();                  // страница, на которой нажали: по ней программа выбирает бинд
  if (e == KE_UP) {
    doc["ms"] = key.duration();
    doc["held"] = key.held();            // было удержание - значит это не короткое нажатие
  }
  send(doc);
}

// Bluetooth-клавиатуру подключили или отключили
static void hostBt() {
  logEv(LG_BT, kbConnected());
  JsonDocument doc;
  doc["t"] = "bt";
  doc["on"] = kbConnected();
  send(doc);
}

void hostPage() {
  JsonDocument doc;
  doc["t"] = "page";
  doc["p"] = appPage();
  doc["n"] = cfg.pages;
  send(doc);
}

void hostSleep() {
  JsonDocument doc;
  doc["t"] = "sleep";
  send(doc);
}


// Журнал платы кусками по LOG_CHUNK записей начиная с from (Log.h, PROTOCOL.md «log»)
static void sendLog(uint32_t from) {
  LogEntry e[LOG_CHUNK];
  uint16_t n = logRead(from, e, LOG_CHUNK);
  JsonDocument doc;
  doc["t"] = "log";
  doc["from"] = from;                    // с какой записи кусок (старше первой оставшейся не бывает)
  doc["end"] = logEnd();                 // номер следующей записи: всё, что меньше, можно забрать
  doc["first"] = logFirst();
  doc["now"] = millis();                 // по нему программа переводит время записей в часы
  doc["boot"] = logBoots();
  doc["heap"] = ESP.getFreeHeap();
  doc["minheap"] = ESP.getMinFreeHeap();
  JsonArray a = doc["e"].to<JsonArray>();
  for (uint16_t i = 0; i < n; i++) {
    JsonArray x = a.add<JsonArray>();
    x.add(e[i].ms);
    x.add(e[i].ev);
    x.add(e[i].a);
    x.add(e[i].b);
  }
  sendWait(doc);
}


// ================================================ // КОМАНДЫ ОТ ПРОГРАММЫ
// Что из этого записать в журнал (кроме ping, kb и log: пингов слишком много, у kb своя запись).
// Кадры светомузыки (leds) программа шлёт 40 раз в секунду: серия подряд - одна запись, иначе за полминуты
// они вытеснили бы из журнала всё остальное
static void logCmd(const char* t) {
  static bool frames = false;            // последней записанной командой был leds
  bool leds = !strcmp(t, "leds");
  if (leds && frames) return;
  frames = leds;
  if (!strcmp(t, "led")) return;         // у led своя запись - с подробностями (LG_LED)
  static const char* const NAMES[] = {"hello", "set", "page", "leds", "led", "auto", "defaults", "fx", "reboot", "sleep"};
  for (uint8_t i = 0; i < sizeof(NAMES) / sizeof(NAMES[0]); i++) {
    if (!strcmp(t, NAMES[i])) return logEv(LG_CMD, i + 1);   // номера - как LogCmd
  }
}

static void onCommand(const char* s, uint16_t len) {
  JsonDocument doc;
  if (deserializeJson(doc, s, len)) {
    logEv(LG_ERR, 1, len);
    sendError("json");
    return;
  }
  bool lost = !hostConnected();          // программа молчала дольше HOST_TIMEOUT: плата уже забыла её картинку на ленте
  uint32_t now = millis();
  // В журнал - связь: программа появилась (a = 1 - впервые после включения) или долго молчала
  if (!lastRxMs) logEv(LG_HOST_ON, 1);
  else if (lost) logEv(LG_HOST_ON, 0, logMs(now - lastRxMs));
  else if (now - lastRxMs >= LOG_GAP_MS) logEv(LG_GAP, 0, logMs(now - lastRxMs));
  lastRxMs = stampOf(now);
  const char* t = doc["t"] | "";
  logCmd(t);
  // Сказать ей об этом состоянием, как после перезагрузки, - она пришлёт картинку заново.
  // hello, set и defaults отвечают состоянием сами
  if (lost && strcmp(t, "hello") && strcmp(t, "set") && strcmp(t, "defaults")) hostState(LS_LOST);

  if (!strcmp(t, "ping")) {              // держит связь, когда больше слать нечего
    if (kbChanged()) hostBt();           // Bluetooth только что сменился - сначала событием, чтобы pong ему не противоречил
    JsonDocument r;
    r["t"] = "pong";
    r["bt"] = kbConnected();             // программа сверяется раз в секунду: вдруг событие bt до неё не дошло
    send(r);

  } else if (!strcmp(t, "hello")) {      // программа подключилась - отдать ей всё
    kbReleaseAll();                      // новая программа не знает, что зажимала прежняя
    hostState(LS_HELLO);

  } else if (!strcmp(t, "kb")) {         // нажать как клавиатура - зажато ровно это: {"m": модификаторы, "k": [коды HID]}
    uint8_t keys[KB_KEYS];
    uint8_t n = 0;
    for (JsonVariantConst k : doc["k"].as<JsonArrayConst>()) {
      if (n < KB_KEYS) keys[n++] = k | 0;
    }
    kbSet(doc["m"] | 0, keys, n);

  } else if (!strcmp(t, "set")) {        // настройки (только присланные поля)
    settingsFromJson(doc["v"].as<JsonObjectConst>());
    if (appPage() >= cfg.pages) appSetPage(cfg.pages - 1);   // страниц стало меньше
    storeChanged();
    hostState(LS_SET);                   // в ответ - что получилось: плата могла поправить значения

  } else if (!strcmp(t, "page")) {       // перейти на страницу (ответ - событие page)
    appSetPage(doc["p"] | 0);

  } else if (!strcmp(t, "leds")) {       // все светодиоды разом, просто цветом: {"c": [c0, c1, ...]}
    JsonArrayConst c = doc["c"];
    for (uint8_t i = 0; i < NUM_LEDS; i++) {
      hostLeds[i] = Led();
      if (i < c.size()) colorFromJson(c[i], hostLeds[i].c[0]);
    }
    hostLedsOn = true;

  } else if (!strcmp(t, "led")) {        // один светодиод (без "i" - все) с узором: {"i": 0, "c": [c1, c2], "pat": 1, "ms": 500}
    Led l;
    ledFromJson(l, doc.as<JsonObjectConst>());
    int i = doc["i"] | -1;
    const CRGB& c = l.c[0];                // цвет в журнал - в 16 битах (RGB565), для «какой это был цвет» хватает
    logEv(LG_LED, (uint8_t)((i < 0 ? 0 : i + 1) | (l.pattern << 4)), (uint16_t)((c.r >> 3) << 11 | (c.g >> 2) << 5 | c.b >> 3));
    if (i >= NUM_LEDS) return;
    for (uint8_t j = 0; j < NUM_LEDS; j++) {
      if (i < 0 || i == j) hostLeds[j] = l;
    }
    hostLedsOn = true;

  } else if (!strcmp(t, "auto")) {       // программа отдаёт ленту плате (номер страницы)
    hostLedsOn = false;

  } else if (!strcmp(t, "defaults")) {   // вернуть настройки по умолчанию
    settingsDefault();
    if (appPage() >= cfg.pages) appSetPage(cfg.pages - 1);
    storeChanged();
    hostState(LS_DEFAULTS);

  } else if (!strcmp(t, "fx")) {         // показать эффект нажатия, как будто нажали кнопку k (кнопка «Показать» в программе)
    appPressFx(doc["k"] | 1);

  } else if (!strcmp(t, "reboot")) {
    storeSaveNow();
    rebootAt = stamp();

  } else if (!strcmp(t, "sleep")) {      // сон до нажатия любой кнопки (кнопка «Усыпить плату» в программе)
    sleepAsked = true;

  } else if (!strcmp(t, "log")) {        // журнал платы: {"from": номер записи} -> кусок журнала
    sendLog(doc["from"].as<uint32_t>());

  } else {
    logEv(LG_ERR, 2);
    sendError("cmd", t);
  }
}


void hostBegin() {
  uint64_t mac = ESP.getEfuseMac();
  for (uint8_t i = 0; i < 6; i++) sprintf(deviceId + i * 2, "%02X", (uint8_t)(mac >> (8 * i)));
  // Начало SHA-256 файла firmware.elf: esptool вписывает его в образ при сборке. Программа читает то же место
  // во вложенной в неё прошивке (flash.rs, app_hash) и сравнивает
  const uint8_t* sha = esp_app_get_description()->app_elf_sha256;
  for (uint8_t i = 0; i < FW_ID_BYTES; i++) sprintf(buildId + i * 2, "%02x", sha[i]);

  Serial.setRxBufferSize(1024);          // запас, если программа пришлёт пачку команд
  Serial.begin(115200);                  // у USB-порта скорость ни на что не влияет. Serial только принимает: отправка - txPump
  Serial.setTxTimeoutMs(0);              // на всякий случай: если что-то всё же напишет в Serial - не ждать
  hostState(LS_BOOT);
}

void hostTick() {
  txPump();                              // что не влезло в порт с прошлого раза
  // строка за строкой. '\r' тоже конец строки: программа может слать "\r\n"
  while (Serial.available()) {
    char c = Serial.read();
    if (c == '\n' || c == '\r') {
      if (lineLong) {
        logEv(LG_ERR, 3);
        sendError("long");
      }
      else if (lineLen) onCommand(line, lineLen);
      lineLen = 0;
      lineLong = false;
    } else if (lineLen < MAX_LINE) {
      line[lineLen++] = c;
    } else {
      lineLong = true;
    }
  }
  if (rebootAt && millis() - rebootAt > 100) ESP.restart();   // чуть позже, чтобы ответ успел уйти
  if (sleepAsked) appSleep();        // сама пришлёт sleep, сохранит настройки, отпустит Bluetooth и уйдёт из USB

  // Программа пропала (выдернули USB, закрыли) посреди удержания - отпустить клавиши, иначе так и останутся зажатыми
  static bool was = false;
  bool now = hostConnected();
  if (was && !now) {
    logEv(LG_HOST_OFF, 0, logMs(millis() - lastRxMs));
    kbReleaseAll();
  }
  was = now;
  if (kbChanged()) hostBt();
}

bool hostConnected() {
  return lastRxMs && millis() - lastRxMs < HOST_TIMEOUT;
}
