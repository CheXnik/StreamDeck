#include "HostLink.h"
#include <ArduinoJson.h>
#include <esp_app_desc.h>
#include "App.h"
#include "Effects.h"
#include "Store.h"
#include "BtKeyboard.h"

static char line[MAX_LINE + 1];         // строка, которая сейчас принимается
static uint16_t lineLen = 0;
static bool lineLong = false;           // строка не влезла в буфер - выбрасываем её до конца
static uint32_t lastRxMs = 0;           // когда пришло последнее сообщение (0 = ни одного)
static uint32_t rebootAt = 0;
static char deviceId[13];               // уникальный id платы (MAC): по нему программа отличает одну плату от другой
static char buildId[FW_ID_BYTES * 2 + 1];   // сборка прошивки: по ней программа видит, та ли прошивка на плате

static const char* const EVENTS[] = {"", "down", "hold", "up"};   // по порядку KeyEvent


// ================================================ // ОТПРАВКА
// Строка уходит одной записью - сообщения не перемешиваются
static void send(JsonDocument& doc) {
  String s;
  serializeJson(doc, s);
  s += '\n';
  Serial.write((const uint8_t*)s.c_str(), s.length());
}

static void sendError(const char* e, const char* cmd = nullptr) {
  JsonDocument doc;
  doc["t"] = "err";
  doc["e"] = e;
  if (cmd) doc["cmd"] = cmd;
  send(doc);
}

void hostState() {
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


// ================================================ // КОМАНДЫ ОТ ПРОГРАММЫ
static void onCommand(const char* s, uint16_t len) {
  JsonDocument doc;
  if (deserializeJson(doc, s, len)) {
    sendError("json");
    return;
  }
  bool lost = !hostConnected();          // программа молчала дольше HOST_TIMEOUT: плата уже забыла её картинку на ленте
  lastRxMs = millis() | 1;
  const char* t = doc["t"] | "";
  // Сказать ей об этом состоянием, как после перезагрузки, - она пришлёт картинку заново.
  // hello, set и defaults отвечают состоянием сами
  if (lost && strcmp(t, "hello") && strcmp(t, "set") && strcmp(t, "defaults")) hostState();

  if (!strcmp(t, "ping")) {              // держит связь, когда больше слать нечего
    if (kbChanged()) hostBt();           // Bluetooth только что сменился - сначала событием, чтобы pong ему не противоречил
    JsonDocument r;
    r["t"] = "pong";
    r["bt"] = kbConnected();             // программа сверяется раз в секунду: вдруг событие bt до неё не дошло
    send(r);

  } else if (!strcmp(t, "hello")) {      // программа подключилась - отдать ей всё
    kbReleaseAll();                      // новая программа не знает, что зажимала прежняя
    hostState();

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
    hostState();                         // в ответ - что получилось: плата могла поправить значения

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
    hostState();

  } else if (!strcmp(t, "fx")) {         // показать эффект нажатия, как будто нажали кнопку k (кнопка «Показать» в программе)
    appPressFx(doc["k"] | 1);

  } else if (!strcmp(t, "reboot")) {
    storeSaveNow();
    rebootAt = millis() | 1;

  } else {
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
  Serial.setTxBufferSize(1024);
  Serial.begin(115200);                  // у USB-порта скорость ни на что не влияет
  Serial.setTxTimeoutMs(0);              // порт никто не читает - не ждать, а выбросить: иначе кнопки и лента подвиснут
  hostState();
}

void hostTick() {
  // строка за строкой. '\r' тоже конец строки: программа может слать "\r\n"
  while (Serial.available()) {
    char c = Serial.read();
    if (c == '\n' || c == '\r') {
      if (lineLong) sendError("long");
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

  // Программа пропала (выдернули USB, закрыли) посреди удержания - отпустить клавиши, иначе так и останутся зажатыми
  static bool was = false;
  bool now = hostConnected();
  if (was && !now) kbReleaseAll();
  was = now;
  if (kbChanged()) hostBt();
}

bool hostConnected() {
  return lastRxMs && millis() - lastRxMs < HOST_TIMEOUT;
}
