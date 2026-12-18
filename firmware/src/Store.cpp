#include "Store.h"
#include "Log.h"
#include "Stamp.h"
#include <LittleFS.h>
#include "Effects.h"

Settings cfg;

static uint32_t dirtyAt = 0;            // когда поменяли (0 = сохранено)
static const char* FILE_MAIN = "/config.json";
static const char* FILE_TMP = "/config.tmp";

static int readNum(JsonObjectConst o, const char* key, int def, int lo, int hi) {
  int v = o[key] | def;
  return constrain(v, lo, hi);
}

void settingsDefault() {
  cfg = Settings();
  for (uint8_t p = 0; p < MAX_PAGES; p++) {   // от синего по кругу радуги: у соседних страниц цвета разные
    cfg.pageColor[p] = CHSV(160 + p * 256 / MAX_PAGES, 255, 255);
  }
}

void settingsToJson(JsonObject o) {
  o["bright"] = cfg.bright;
  JsonArray wb = o["wb"].to<JsonArray>();
  for (uint8_t i = 0; i < 3; i++) wb.add(cfg.wb[i]);
  o["eq"] = cfg.eq;
  o["rev"] = cfg.reversed;
  o["pages"] = cfg.pages;
  o["menu"] = cfg.menuKey;
  o["hold"] = cfg.holdMs;
  o["pms"] = cfg.pageMs;
  o["idle"] = cfg.idle;
  o["ic"] = colorToJson(cfg.idleColor);
  JsonArray pc = o["pc"].to<JsonArray>();
  for (uint8_t p = 0; p < MAX_PAGES; p++) pc.add(colorToJson(cfg.pageColor[p]));
  o["fx"] = cfg.pressFx;
  o["fxc"] = colorToJson(cfg.pressColor);
  o["fxms"] = cfg.pressMs;
  o["sleep"] = cfg.sleepSec;
}

void settingsFromJson(JsonObjectConst o) {
  if (o.isNull()) return;
  cfg.bright = readNum(o, "bright", cfg.bright, 0, 255);
  JsonArrayConst wb = o["wb"];
  for (uint8_t i = 0; i < 3 && i < wb.size(); i++) {
    int v = wb[i] | (int)cfg.wb[i];
    cfg.wb[i] = constrain(v, 0, 255);
  }
  cfg.eq = readNum(o, "eq", cfg.eq, 0, 100);
  cfg.reversed = o["rev"] | cfg.reversed;
  cfg.pages = readNum(o, "pages", cfg.pages, 1, MAX_PAGES);
  cfg.menuKey = readNum(o, "menu", cfg.menuKey, 0, NUM_KEYS);
  cfg.holdMs = readNum(o, "hold", cfg.holdMs, 100, 5000);
  cfg.pageMs = readNum(o, "pms", cfg.pageMs, 0, 10000);
  cfg.idle = o["idle"] | cfg.idle;
  colorFromJson(o["ic"], cfg.idleColor);
  JsonArrayConst pc = o["pc"];
  for (uint8_t p = 0; p < MAX_PAGES && p < pc.size(); p++) colorFromJson(pc[p], cfg.pageColor[p]);
  cfg.pressFx = readNum(o, "fx", cfg.pressFx, 0, PF_COUNT - 1);
  colorFromJson(o["fxc"], cfg.pressColor);
  cfg.pressMs = readNum(o, "fxms", cfg.pressMs, 100, 3000);
  cfg.sleepSec = readNum(o, "sleep", cfg.sleepSec, 5, 300);
}

void storeLoad() {
  settingsDefault();

  const char* path = LittleFS.exists(FILE_MAIN) ? FILE_MAIN : FILE_TMP;   // tmp - если питание пропало посреди сохранения
  if (!LittleFS.exists(path)) return;     // первый запуск - работаем на стандартных
  File f = LittleFS.open(path, "r");
  if (!f) return;
  JsonDocument doc;
  DeserializationError err = deserializeJson(doc, f);
  f.close();
  if (err) return;                        // файл испорчен - работаем на стандартных

  settingsFromJson(doc["set"].as<JsonObjectConst>());
}

void storeSaveNow() {
  uint32_t t = millis();                 // запись во флеш останавливает процессор - в журнал, сколько она шла
  JsonDocument doc;
  doc["v"] = 1;
  settingsToJson(doc["set"].to<JsonObject>());

  File f = LittleFS.open(FILE_TMP, "w");
  if (!f) {
    logEv(LG_SAVE, 1, logMs(millis() - t));   // a = 1 - не записалось
    return;
  }
  serializeJson(doc, f);
  f.close();
  LittleFS.remove(FILE_MAIN);
  LittleFS.rename(FILE_TMP, FILE_MAIN);
  dirtyAt = 0;
  logEv(LG_SAVE, 0, logMs(millis() - t));
}

void storeChanged() {
  dirtyAt = stamp();
}

void storeTick() {
  if (dirtyAt && millis() - dirtyAt >= SAVE_DELAY_MS) storeSaveNow();
}

void storeFlush() {
  if (dirtyAt) storeSaveNow();
}
