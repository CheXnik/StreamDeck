#include "BtKeyboard.h"
#include <NimBLEDevice.h>
#include <NimBLEHIDDevice.h>
#include <atomic>
#include "config.hpp"
#include "Log.h"

// Описание отчётов для компьютера: обычная клавиатура, как у USB. Отчёт 1 от платы: байт модификаторов,
// пустой байт, 6 клавиш (коды HID, страница 7). Отчёт 1 от компьютера - лампочки Caps Lock и т.п.: плата их принимает и молчит
static const uint8_t REPORT_MAP[] = {
  0x05, 0x01,  // Usage Page (Generic Desktop)
  0x09, 0x06,  // Usage (Keyboard)
  0xA1, 0x01,  // Collection (Application)
  0x85, 0x01,  //   Report ID (1)
  0x05, 0x07,  //   Usage Page (Keyboard/Keypad)
  0x19, 0xE0,  //   Usage Minimum (Left Control)
  0x29, 0xE7,  //   Usage Maximum (Right GUI)
  0x15, 0x00,  //   Logical Minimum (0)
  0x25, 0x01,  //   Logical Maximum (1)
  0x75, 0x01,  //   Report Size (1)
  0x95, 0x08,  //   Report Count (8)
  0x81, 0x02,  //   Input (Data, Variable, Absolute) - модификаторы, по биту на каждый
  0x95, 0x01,  //   Report Count (1)
  0x75, 0x08,  //   Report Size (8)
  0x81, 0x01,  //   Input (Constant) - пустой байт
  0x95, 0x05,  //   Report Count (5)
  0x75, 0x01,  //   Report Size (1)
  0x05, 0x08,  //   Usage Page (LEDs)
  0x19, 0x01,  //   Usage Minimum (Num Lock)
  0x29, 0x05,  //   Usage Maximum (Kana)
  0x91, 0x02,  //   Output (Data, Variable, Absolute) - лампочки
  0x95, 0x01,  //   Report Count (1)
  0x75, 0x03,  //   Report Size (3)
  0x91, 0x01,  //   Output (Constant) - добивка до байта
  0x95, 0x06,  //   Report Count (6)
  0x75, 0x08,  //   Report Size (8)
  0x15, 0x00,  //   Logical Minimum (0)
  0x25, 0x73,  //   Logical Maximum (F24)
  0x05, 0x07,  //   Usage Page (Keyboard/Keypad)
  0x19, 0x00,  //   Usage Minimum (0)
  0x29, 0x73,  //   Usage Maximum (F24)
  0x81, 0x00,  //   Input (Data, Array, Absolute) - 6 клавиш
  0xC0,        // End Collection
};

static NimBLECharacteristic* input = nullptr;
// Меняются из потока Bluetooth, читаются из loop()
static std::atomic<bool> secured{false};     // соединение зашифровано (плата и компьютер связаны)
static std::atomic<bool> subscribed{false};  // компьютер подписался на нажатия - без этого он их не примет
static bool told = false;                    // что последним сказали программе через kbChanged
static uint8_t report[2 + KB_KEYS];          // что сейчас зажато (последний отправленный отчёт)


// ================================================ // СОБЫТИЯ BLUETOOTH
// Всё, что делает связь, - в журнал платы (Log.h): по нему видно, рвался ли Bluetooth и почему
class ServerEvents : public NimBLEServerCallbacks {
  void onConnect(NimBLEServer*, NimBLEConnInfo&) override {
    logEv(LG_BLE, LB_CONNECT);
  }
  void onDisconnect(NimBLEServer*, NimBLEConnInfo&, int reason) override {
    logEv(LG_BLE, LB_DISCONNECT, (uint16_t)reason);
    secured = false;                         // компьютер сам отпускает клавиши отключившейся клавиатуры
    subscribed = false;                      // реклама возобновится сама (advertiseOnDisconnect): можно подключиться снова
  }
  // И при первом связывании, и при каждом переподключении уже связанного компьютера
  void onAuthenticationComplete(NimBLEConnInfo& info) override {
    secured = info.isEncrypted();
    logEv(LG_BLE, LB_AUTH, info.isEncrypted());
  }
  void onConnParamsUpdate(NimBLEConnInfo& info) override {
    logEv(LG_BLE, LB_PARAMS, info.getConnInterval());
  }
};

class InputEvents : public NimBLECharacteristicCallbacks {
  // Подписка: компьютер включил уведомления (бит 1). У связанного компьютера она восстанавливается сама при переподключении
  void onSubscribe(NimBLECharacteristic*, NimBLEConnInfo&, uint16_t value) override {
    subscribed = value & 1;
    logEv(LG_BLE, LB_SUBSCRIBE, value & 1);
  }
};


void kbBegin() {
  NimBLEDevice::init(DEVICE_NAME);
  NimBLEDevice::setSecurityAuth(true, false, true);           // связать один раз и запомнить, без PIN, защищённое соединение
  NimBLEDevice::setSecurityIOCap(BLE_HS_IO_NO_INPUT_OUTPUT);  // ни экрана, ни клавиш для PIN: подключается одним нажатием

  NimBLEServer* server = NimBLEDevice::createServer();
  server->setCallbacks(new ServerEvents());
  server->advertiseOnDisconnect(true);

  NimBLEHIDDevice* hid = new NimBLEHIDDevice(server);
  hid->setManufacturer(DEVICE_NAME);
  hid->setPnp(0x01, 0x02E5, 0x0001, 0x0100);   // id производителя в Bluetooth SIG: 0x02E5 - Espressif (чип платы)
  hid->setHidInfo(0x00, 0x01);                 // страна не указана, может будить компьютер
  hid->setReportMap((uint8_t*)REPORT_MAP, sizeof(REPORT_MAP));
  hid->setBatteryLevel(100);                   // батарейки нет (питание по USB), а сервис обязателен
  input = hid->getInputReport(1);
  input->setCallbacks(new InputEvents());
  hid->getOutputReport(1);                     // лампочки от компьютера: без них некоторые компьютеры не верят, что это клавиатура
  server->start();

  NimBLEAdvertising* adv = NimBLEDevice::getAdvertising();
  adv->setAppearance(0x03C1);                  // значок клавиатуры в списке Bluetooth
  adv->addServiceUUID(hid->getHidService()->getUUID());
  adv->setName(DEVICE_NAME);
  adv->setPreferredParams(6, 12);              // интервал 7.5..15 мс: нажатие доходит без заметной задержки
  adv->start();
}

bool kbConnected() {
  return secured && subscribed;
}

bool kbChanged() {
  bool now = kbConnected();
  if (now == told) return false;
  told = now;
  memset(report, 0, sizeof(report));         // новое подключение или обрыв: компьютер считает, что ничего не зажато
  return true;
}

void kbSet(uint8_t mods, const uint8_t* keys, uint8_t n) {
  uint8_t r[sizeof(report)] = {mods, 0};
  for (uint8_t i = 0; i < n && i < KB_KEYS; i++) r[2 + i] = keys[i];
  if (!memcmp(r, report, sizeof(r))) return;                     // уже так
  uint16_t what = r[2] | (uint16_t)(n < KB_KEYS ? n : KB_KEYS) << 8;   // для журнала: первая клавиша и сколько их
  if (!kbConnected()) {                                          // некому: нажатие пропало - видно в журнале
    logEv(LG_KB_SKIP, mods, what);
    return;
  }
  logEv(LG_KB, mods, what);
  memcpy(report, r, sizeof(r));
  input->setValue(report, sizeof(report));
  input->notify();
}

void kbReleaseAll() {
  kbSet(0, nullptr, 0);
}

void kbEnd() {
  NimBLEServer* server = NimBLEDevice::getServer();
  if (server) {
    server->advertiseOnDisconnect(false);    // не звать компьютер обратно
    NimBLEDevice::stopAdvertising();
    // Отключиться самой: компьютер сразу видит, что клавиатура ушла, а не ждёт, пока связь истечёт
    for (uint16_t h : server->getPeerDevices()) server->disconnect(h);
    for (uint32_t t = millis(); server->getConnectedCount() && millis() - t < 300;) delay(10);
  }
  NimBLEDevice::deinit();                    // Bluetooth выключен целиком, вместе с радио (объекты остаются целыми)
  secured = false;
  subscribed = false;
}
