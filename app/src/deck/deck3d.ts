// ================================================ // 3D-ВИД STREAMDECK
// Модель - model/streamdeck.glb: выгружена из SolidCraft («3d models/StreamDeck-ui.sc»), детали case, ring, bottom,
// esp32 и колпачки keycap_1..keycap_6. Рисует three.js (vendor/three, без сети и сборщика).
// Холст лежит под всем окном, а устройство стоит посередине свободного места между панелями (setFree).
// Ракурсы (VIEWS) меняются плавно: общий вид, сверху, лента крупно, разъём USB сзади, корпус на просвет с платой внутри.
// Окно (deck/view.ts) только сообщает, что показать: подписи и состояние кнопок, цвета ленты, цвета деталей, ракурс,
// и узнаёт, по какой кнопке щёлкнули (onPick). Что можно сказать виду - deck/types.ts (DeckView).
// Грузится отдельно (import() из view.ts) вместе с three.js - сразу при открытии окна
import * as THREE from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';
import { RoomEnvironment } from 'three/addons/environments/RoomEnvironment.js';
import type { LedLook } from '../gen/LedLook';
import type { DeckView, Free, KeyFace, ViewName } from './types';

type RGB = [number, number, number];
/** Положение камеры: углы, угол обзора, половина видимой высоты (мм), точка взгляда, сдвиг картинки (px) */
interface Cam { az: number; pol: number; fov: number; size: number; tx: number; ty: number; tz: number; ox: number; oy: number }
interface ViewDef { az: number; pol: number; fov: number; box: number[][]; fill: [number, number]; xray?: boolean }
type StdMesh = THREE.Mesh<THREE.BufferGeometry, THREE.MeshStandardMaterial>;
type BasicMesh = THREE.Mesh<THREE.BufferGeometry, THREE.MeshBasicMaterial>;
/** Колпачок: сетка, наклейки (подпись, рамка, номер), холсты подписи и номера, что на нём сейчас и куда он едет */
interface Key {
  mesh: StdMesh; decal: BasicMesh; frame: BasicMesh; mark: BasicMesh;
  canvas: HTMLCanvasElement; tex: THREE.CanvasTexture; num: THREE.CanvasTexture;
  info: KeyFace | null; drawn: string; travel: number; glow: number; hover: boolean;
}
/** Строки подписи; cut - не влезло, broken - слово резали по буквам */
type Lines = string[] & { cut?: boolean; broken?: boolean };
/** Крючки стенда замеров (claude-docs/bench): в программе их нет, вызовы ничего не делают */
interface BenchHooks { __onRenderer?: (r: THREE.WebGLRenderer) => void; __onDeck?: (d: object) => void }
const bench = window as Window & BenchHooks;

// ================================================ // РАЗМЕРЫ МОДЕЛИ
// Координаты как в SolidCraft: миллиметры, Z вверх, Y - от ленты к дальнему ряду кнопок
const KEY_X = [39.9509, 58.9509, 77.9509];         // столбцы кнопок
const KEY_Y = [38.9018, 19.9018];                  // ряд 1-2-3 (дальний), ряд 4-5-6 (у ленты)
const KEY_TOP = 11.5333;                           // плоский верх колпачка (низ - 7.0)
const TOP_SIZE = 15.0;                             // наклейка с подписью: верх колпачка 15.3 мм, углы R 1.9
const LABEL_R = 58;                                // скругление рамки на холсте подписи 512×512 (как углы колпачка)
const TRAVEL = 2.4;                                // насколько уходит нажатая кнопка
const PLATE_TOP = 3.0;                             // верх корпуса под колпачками: дырки 14×14 мм под переключатели
const LED_X = [44.9364, 51.9364, 58.9364, 65.9364, 72.9364]; // окошки ленты 5×5 мм, светодиод 1 слева
const LED_Z = -3.514, WALL_Y = 4.9018;             // середина окошек по высоте, передняя стенка
const CENTER = [58.9509, 29.4018, -13];            // середина корпуса по X и Y, низ дна по Z
const CASE_PARTS = ['case', 'ring', 'bottom'];

// ================================================ // РАКУРСЫ
// az - поворот вокруг вертикали (0 - лента к нам), pol - наклон (0 - ровно сверху), fov - угол камеры (маленький - почти
// без перспективы). box - что должно поместиться в свободное место: [x, y, z] от и до, в координатах сцены (мм, Y вверх,
// начало - середина дна). fill - какую долю свободного места занять по ширине и высоте
const ALL = [[-34, 0, -24.5], [34, 24.5, 24.5]];
const VIEWS: Record<ViewName, ViewDef> = {
  home: { az: -0.3, pol: 0.74, fov: 24, box: ALL, fill: [0.83, 0.8] },
  top: { az: 0, pol: 0.0001, fov: 5, box: [[-34, 20, -24.5], [34, 24.5, 27]], fill: [0.77, 0.8] },
  strip: { az: -0.34, pol: 1.2, fov: 24, box: [[-29, 0, 22], [29, 18, 26]], fill: [0.9, 0.6] },
  usb: { az: Math.PI - 0.66, pol: 1.04, fov: 24, box: [[-34, -12, -90], [34, 24.5, 24.5]], fill: [0.96, 0.82] },
  inside: { az: Math.PI - 0.5, pol: 0.82, fov: 24, box: ALL, fill: [0.84, 0.76], xray: true },
};
// Ковёр под устройством: ширина, глубина и толщина ворса, мм. Лежит длинной стороной вдоль стола: если w больше d,
// картинка сама повернётся набок. Узор - картинка public/rug.jpg (её же предзагружает index.html)
const RUG = { w: 142, d: 94.7, h: 1.7, url: '/rug.jpg' };
// Задний край стола: как далеко за серединой устройства, толщина столешницы и скругление кромки, мм. Через него уходит провод
const DESK = { edge: 84, thick: 24, round: 2.5 };
// Лампа над столом: где висит (мм, середина дна - начало), угол конуса, мягкость края, цвет света
const LAMP = { at: new THREE.Vector3(-70, 262, -46), angle: 0.37, soft: 0.97, color: new THREE.Color('#ffe3c4') };
const CALM = matchMedia('(prefers-reduced-motion: reduce)').matches;
// Сколько пикселей холста видеокарта успевает рисовать: на Retina плотность 2, но в большом окне (5K во весь экран -
// 14 млн пикселей) M2 давал 40-60 кадров вместо 72, а буферы сглаживания занимали сотни мегабайт. Больше MAX_PIXELS
// на весь холст - плотность ниже: окно 1280×820 не трогает (4.2 млн), 2560×1380 → 1.3. При 8 млн ракурсы «сверху»
// и «лента» в большом окне всё ещё проседали до 55 кадров (замерено в WKWebView на M2)
const MAX_PIXELS = 6e6;
const pixelRatio = (w: number, h: number) => Math.min(window.devicePixelRatio || 1, 2, Math.sqrt(MAX_PIXELS / Math.max(1, w * h)));

const ACCENT = new THREE.Color('#ff6a2b');
const WHITE = new THREE.Color('#ffffff');
const FONT = '"Onest", system-ui, -apple-system, "Segoe UI", sans-serif';

// ================================================ // СОЗДАТЬ ВИД
// shot - снимок прошлого раза (data: URL): виден под холстом, пока не нарисован первый кадр
export async function createDeckView({ model, accent = '#ff6a2b', shot = '' }: { model: string; accent?: string; shot?: string }): Promise<DeckView> {
  ACCENT.set(accent);
  const modelLoading = new GLTFLoader().loadAsync(model);   // модель грузится, пока готовятся свет и сцена
  // шрифт подписей: не успел за секунду - рисуем системным, потом перерисуем
  const fontLoading = document.fonts ? Promise.all(['Ая', 'Az'].map(t => document.fonts.load('700 80px "Onest"', t))).catch(() => {}) : Promise.resolve();
  const rugLoading = new THREE.TextureLoader().loadAsync(RUG.url).catch(() => null);
  const el = document.createElement('div');
  el.className = 'view3d';
  if (shot) {
    el.classList.add('shot');
    el.style.setProperty('--shot', 'url("' + shot + '")');
  }
  const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: 'low-power' });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.NeutralToneMapping; // цвета деталей - как выбраны, без сдвига тона
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFShadowMap;
  renderer.setClearColor(0x000000, 0);              // фон - у элемента в CSS
  el.append(renderer.domElement);
  bench.__onRenderer?.(renderer);

  // ---------- свет: тёмная комната и направленная лампа над столом ----------
  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture; // слабые отражения: чёрный пластик не сливается с темнотой
  scene.environmentIntensity = 0.3;
  // Лампа стоит на месте и не ездит за камерой: крутишь устройство - тени и пятно света остаются на столе
  // На устройство свет почти белый: чёрный пластик остаётся чёрным. Теплее он на дереве и ковре (LAMP.color)
  const lamp = new THREE.SpotLight(0xfff3e6, 4.4, 0, LAMP.angle, LAMP.soft, 0);
  lamp.position.copy(LAMP.at);
  lamp.castShadow = true;
  lamp.shadow.mapSize.set(2048, 2048);
  lamp.shadow.radius = 6;
  lamp.shadow.camera.near = 120;
  lamp.shadow.camera.far = 420;
  lamp.shadow.bias = -0.0006;
  lamp.shadow.normalBias = 0.05;
  scene.add(lamp, lamp.target);
  // А эти едут с камерой: холодная кромка по рёбрам корпуса и немного света на переднюю стенку
  const rig = new THREE.Group();
  const rim = new THREE.DirectionalLight(0xd5deff, 2.2);
  rim.position.set(120, 34, -90);
  const front = new THREE.DirectionalLight(0xfff4e6, 1.0);
  front.position.set(-40, 26, 140);
  rig.add(rim, rim.target, front, front.target);
  scene.add(rig, new THREE.HemisphereLight(0xfff2e2, 0x4a3524, 0.4));

  // ---------- стол из дуба, на нём ковёр, на ковре устройство ----------
  // Дно корпуса - на высоте 0, значит верх ковра - там же, а стол ниже на его толщину
  const flat = (w: number, d: number, y: number, mat: THREE.Material, order: number) => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(w, d), mat);
    m.rotation.x = -Math.PI / 2;
    m.position.y = y;
    m.renderOrder = order;
    scene.add(m);
    return m;
  };
  const shadowMat = new THREE.ShadowMaterial({ opacity: 0.74 });
  const table = new THREE.Mesh(tableGeometry(), tableMaterial());
  table.position.y = -RUG.h - 0.3;
  table.renderOrder = 2;                             // после устройства и ковра: закрытое ими не считаем
  scene.add(table);
  const tableShadow = flat(800, 400 + DESK.edge - DESK.round, -RUG.h - 0.15, shadowMat, -3);
  tableShadow.position.z = (400 - DESK.edge + DESK.round) / 2;   // до заднего края стола, дальше - пустота
  const rugTex = await rugLoading;
  let rugShadow: THREE.Mesh | null = null;
  if (rugTex) {
    const rug = new THREE.Mesh(rugGeometry(), rugMaterial(rugTex));
    rug.castShadow = true;
    rug.renderOrder = 1;
    scene.add(rug);
    rugShadow = flat(RUG.w - 1.5, RUG.d - 1.5, -0.1, shadowMat, -1);
    rugShadow.receiveShadow = true;
  } else {                                           // картинка ковра не загрузилась - ставим устройство прямо на стол
    table.position.y = -0.3;
    table.material.uniforms.uTop.value = -0.3;
    tableShadow.position.y = -0.15;
    table.material.uniforms.uRug.value.set(0, 0);
  }
  tableShadow.receiveShadow = true;
  flat(128, 108, -0.2, new THREE.MeshBasicMaterial({ map: contactTexture(), transparent: true, depthWrite: false, toneMapped: false }), -2);
  // Луч лампы в воздухе: плоскость вдоль оси луча, всегда повёрнута к камере. Сверху видна с ребра - и сама пропадает
  const beam = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), beamMaterial());
  beam.matrixAutoUpdate = false;
  beam.frustumCulled = false;
  beam.renderOrder = 5;
  scene.add(beam);
  const bx = new THREE.Vector3(), by = new THREE.Vector3(), bz = new THREE.Vector3(), AXIS = LAMP.at.clone().normalize(), LONG = LAMP.at.length();
  function aimBeam() {
    by.copy(AXIS);
    bz.copy(cam.position).addScaledVector(by, -cam.position.dot(by)).normalize();
    bx.crossVectors(by, bz);
    const wide = 2 * LONG * Math.tan(LAMP.angle);
    beam.matrix.makeBasis(bx.multiplyScalar(wide), by.multiplyScalar(LONG), bz).setPosition(AXIS.x * LONG / 2, AXIS.y * LONG / 2, AXIS.z * LONG / 2);
    beam.matrixWorldNeedsUpdate = true;
    // сверху луч светил бы прямо в глаза - гасим
    beam.material.uniforms.uFade.value = 1 - THREE.MathUtils.smoothstep(cam.position.y / cam.position.length(), 0.8, 0.96);
  }

  // ---------- модель ----------
  const gltf = await modelLoading;
  await Promise.race([fontLoading, new Promise(r => setTimeout(r, 1000))]);
  // glTF - в метрах и с Y вверх; переводим в миллиметры и ставим серединой корпуса в начало, дном на пол
  const world = new THREE.Group();
  world.scale.setScalar(1000);
  world.position.set(-CENTER[0], -CENTER[2], CENTER[1]);
  world.add(gltf.scene);
  scene.add(world);
  // свои детали (подписи, свет ленты) - в координатах SolidCraft: мм, Z вверх
  const dev = new THREE.Group();
  dev.rotation.x = -Math.PI / 2;
  dev.position.copy(world.position);
  scene.add(dev);

  const ghost = { value: 0 };                        // 0 - обычный пластик, 1 - корпус на просвет
  const plastics: THREE.MeshStandardMaterial[] = [];
  const plastic = (c: string) => { const m = printedPlastic(c, ghost); plastics.push(m); return m; };
  const molded = (c: string, rough: number, shade?: boolean) => { const m = moldedPlastic(c, ghost, rough, shade); plastics.push(m); return m; };
  const caseMat = plastic('#1c1f24');
  const solid: THREE.Object3D[] = [];                                  // что отбрасывает тень, пока корпус не на просвет
  for (const name of CASE_PARTS) {
    const part = gltf.scene.getObjectByName(name);
    if (!part) throw new Error('в модели нет детали ' + name);
    part.traverse(o => { if ((o as THREE.Mesh).isMesh) { (o as THREE.Mesh).material = caseMat; o.castShadow = o.receiveShadow = true; solid.push(o); } });
  }
  // плата ESP32-C3 внутри корпуса: видна только на просвет
  const esp = gltf.scene.getObjectByName('esp32');
  const espMat = boardMaterial();
  if (esp) {
    esp.visible = false;
    esp.traverse(o => { if ((o as THREE.Mesh).isMesh) (o as THREE.Mesh).material = espMat; });
  }

  // ---------- кабель USB: воткнут, пока плата видна компьютеру; пропала - вынимается ----------
  const cable = new THREE.Group();
  // белый: гладкий корпус штекера «пилюлей», короткое колечко и плетёный провод
  const gloss = new THREE.MeshStandardMaterial({ color: '#c8c8c6', roughness: 0.42 });
  const steel = new THREE.MeshStandardMaterial({ color: '#c3c6c8', roughness: 0.26, metalness: 0.9 });
  const plate = (w: number, hh: number, rr: number, len: number, y: number, mat: THREE.Material, bevel: number) => {
    const sh = new THREE.Shape(), x = w / 2 - rr, z = hh / 2 - rr;   // прямоугольник со скруглёнными углами
    sh.absarc(x, z, rr, 0, Math.PI / 2).absarc(-x, z, rr, Math.PI / 2, Math.PI).absarc(-x, -z, rr, Math.PI, Math.PI * 1.5).absarc(x, -z, rr, Math.PI * 1.5, Math.PI * 2);
    const g = new THREE.ExtrudeGeometry(sh, { depth: len, bevelEnabled: !!bevel, bevelSize: bevel, bevelThickness: bevel, bevelOffset: -bevel || 0, bevelSegments: 3, curveSegments: 8 });
    const m = new THREE.Mesh(g, mat);
    m.rotation.x = -Math.PI / 2;                     // вытянуть вдоль +Y, от корпуса
    m.position.set(0, y, 0);
    m.castShadow = true;
    cable.add(m);
  };
  plate(8.3, 2.5, 1.24, 8, -6, steel, 0);            // металлический штекер
  plate(11.6, 6, 2.98, 19, 2.4, gloss, 0.95);        // корпус штекера
  const collar = new THREE.Mesh(new THREE.CylinderGeometry(1.75, 2.15, 2.6, 28), gloss);   // вдоль +Y, к проводу уже
  collar.position.y = 22.6;
  collar.castShadow = true;
  cable.add(collar);
  // ---------- провод: упругий, как настоящий ----------
  // Форма - не точки «на глаз», а угол наклона вдоль провода: он меняется плавно, поэтому изломов нет, а круче радиуса
  // ~30 мм провод не гнётся. От штекера идёт почти прямо, ложится на кромку стола, широкой дугой уходит вниз
  // и слегка подворачивает под столешницу. Длина одна и та же: штекер вынули - провод просто сполз за край
  const R_WIRE = 1.55, BACK = DESK.edge - 24.5, OUT = 15, DROP = 2.3;       // OUT, DROP - на сколько отъехал и опустился вынутый штекер
  const REST = -5.35 - RUG.h + R_WIRE - 0.15;        // высота середины провода там, где он лежит на кромке
  const LENGTH = 330, STEP = 0.5;
  function wirePath(y: number, z: number, tilt: number) {                    // откуда выходит и под каким углом (рад, вниз)
    const L1 = BACK - y, FREE = 1.5;                 // до кромки: наклон растёт так, чтобы попасть ровно на неё
    const lean = tilt + Math.max(0, (z - REST - tilt * L1) / L1 * (FREE + 1));
    const bend0 = FREE * (lean - tilt) / L1;         // кривизна у кромки - с неё же начинается дуга
    const TURN = 1.46 - lean, L2 = 46 * TURN, k = Math.min(1, bend0 * L2 / TURN);
    const bend1 = TURN * k / L2, SOFT = 16;
    const angle = (l: number) => {
      if (l < L1) return tilt + (lean - tilt) * Math.pow(l / L1, FREE);
      const v = (l - L1) / L2;
      if (v < 1) return lean + TURN * (k * v + (1 - k) * v * v * (3 - 2 * v));
      const w = l - L1 - L2;                         // висит: доворачивает под стол и выпрямляется под своим весом
      return 1.46 + (bend1 * SOFT + 0.12) * (1 - Math.exp(-w / SOFT)) * (0.55 + 0.45 * Math.exp(-w / 90));
    };
    const pts: THREE.Vector3[] = [];
    for (let l = 0, n = 0; l <= LENGTH; l += STEP, n++) {
      if (n % 12 === 0) pts.push(new THREE.Vector3(3.4 * THREE.MathUtils.smoothstep(l, 4, 120), y, z));
      const a = angle(l + STEP / 2);
      y += Math.cos(a) * STEP;
      z -= Math.sin(a) * STEP;
    }
    return new THREE.CatmullRomCurve3(pts);
  }
  const wire = wirePath(22, 0, 0), slack = wirePath(22 + OUT, -DROP - 1.5, 0.068);
  const weave = weaveTexture();
  weave.repeat.set(Math.round(wire.getLength() / 1.7), 7);
  const cloth = new THREE.MeshStandardMaterial({ color: '#dadad8', roughness: 0.92, map: weave, bumpMap: weave, bumpScale: 1.1 });
  // две формы одного провода: штекер вставлен и вынут; между ними - плавный переход (morph)
  const tubeGeo = new THREE.TubeGeometry(wire, 320, R_WIRE, 20), loose = new THREE.TubeGeometry(slack, 320, R_WIRE, 20);
  tubeGeo.morphAttributes.position = [loose.attributes.position];
  tubeGeo.morphAttributes.normal = [loose.attributes.normal];
  const tube = new THREE.Mesh(tubeGeo, cloth);
  tube.position.set(58.95, 53.9, -7.65);
  tube.receiveShadow = true;
  tube.castShadow = true;
  dev.add(tube);
  dev.add(cable);
  let plugged = true, pull = 0;                      // pull 0 - воткнут, 1 - вынут
  function stepCable(dt: number) {
    const to = plugged ? 0 : 1;
    pull += (to - pull) * Math.min(1, dt * 6);
    if (Math.abs(to - pull) < 0.004) pull = to;
    cable.position.set(58.95, 53.9 + OUT * pull, -7.65 - DROP * pull * pull);
    cable.rotation.x = -0.068 * pull * pull;         // хвост штекера уже за ковром - чуть ниже носа   // сначала выходит из гнезда, потом опускается
    tube.morphTargetInfluences![0] = pull;
    return pull !== to;
  }

  // ---------- переключатели: стоят в дырках корпуса, колпачки надеты на них ----------
  // Без них под колпачками видны пустые дырки и просвет. Корпус - литой, глаже печатного; шток - крестик внутри
  // колпачка, ходит вместе с ним (виден только на просвет). Сами переключатели в модели не нарисованы - строим здесь
  const switchGeo = switchGeometry(), stemGeo = stemGeometry();
  const switchMat = molded('#24272c', 0.5, true), stemMat = molded('#c8352e', 0.5);

  const keys: Key[] = [];
  // наклейка на плоском верху колпачка: холст 512×512 (цвета уже умножены на прозрачность). order - слой поверх подписи
  const stickerTexture = () => {
    const c = document.createElement('canvas');
    c.width = c.height = 512;
    const t = new THREE.CanvasTexture(c);
    t.colorSpace = THREE.SRGBColorSpace;
    t.premultiplyAlpha = true;                       // иначе по краям букв и рамки проступает цвет прозрачных точек
    return t;
  };
  const sticker = (map: THREE.Texture, i: number, order: number): BasicMesh => {
    const m = new THREE.Mesh(new THREE.PlaneGeometry(TOP_SIZE, TOP_SIZE), new THREE.MeshBasicMaterial({
      map, transparent: true, depthWrite: false, toneMapped: false, blending: THREE.CustomBlending, blendSrc: THREE.OneFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
      polygonOffset: true, polygonOffsetFactor: -2 - order, polygonOffsetUnits: -2 - order,
    }));
    m.position.set(KEY_X[i % 3], KEY_Y[Math.floor(i / 3)], KEY_TOP + 0.02 + 0.01 * order);
    m.renderOrder = order;
    m.userData.k = i + 1;
    return m;
  };
  const frameTex = stickerTexture();                 // рамка одна на все кнопки, цвет - у материала
  {
    const g = frameTex.image.getContext('2d')!;
    g.strokeStyle = '#ffffff';
    g.lineWidth = 20;
    roundRect(g, 12, 12, 512 - 24, 512 - 24, LABEL_R - 12);
    g.stroke();
  }
  for (let i = 0; i < 6; i++) {
    const mesh = gltf.scene.getObjectByName('keycap_' + (i + 1)) as StdMesh | undefined;
    if (!mesh || !mesh.isMesh) throw new Error('в модели нет колпачка keycap_' + (i + 1));
    mesh.material = plastic('#1c1f24');
    mesh.castShadow = mesh.receiveShadow = true;
    mesh.userData.k = i + 1;
    solid.push(mesh);
    const sw = new THREE.Mesh(switchGeo, switchMat);
    sw.position.set(KEY_X[i % 3], KEY_Y[Math.floor(i / 3)], 0);
    sw.castShadow = sw.receiveShadow = true;
    solid.push(sw);
    dev.add(sw);
    const stem = new THREE.Mesh(stemGeo, stemMat);  // в координатах колпачка: едет вниз вместе с ним
    stem.position.set(KEY_X[i % 3], KEY_Y[Math.floor(i / 3)], 0);
    stem.userData.k = i + 1;
    mesh.add(stem);
    // наклейка с подписью - на плоском верху колпачка, едет вместе с ним. Поверх - рамка выбранной (акцент) или
    // удерживаемой (белая) кнопки и номер акцентом: отдельными наклейками, которые только включаются (paintMarks).
    // Раньше они были нарисованы в самой подписи, и выбор кнопки (нажали другую на плате) перерисовывал две подписи
    // 512×512 и заново грузил их в видеокарту прямо посреди хода колпачка - кадр 35 мс вместо 14
    const tex = stickerTexture(), num = stickerTexture();
    const decal = sticker(tex, i, 0);
    const frame = sticker(frameTex, i, 1), mark = sticker(num, i, 1);
    frame.visible = mark.visible = false;
    mesh.add(decal, frame, mark);
    keys.push({ mesh, decal, frame, mark, canvas: tex.image, tex, num, info: null, drawn: '', travel: 0, glow: 0, hover: false });
    drawNumber(keys[i]);
  }

  // ---------- лента: за окошками - плотная белая бумага (рассеиватель), светодиоды светят сквозь неё ----------
  // Погашенный - просто белая бумага с волокнами. Горит - бумага светится цветом светодиода, ярче всего посередине
  // (светодиод прямо за ней), и видна неровность бумаги на просвет. Перед окошком - ореол, на столе - пятно света
  const glowTex = radialTexture();
  const paper = paperTextures();
  const leds = LED_X.map((x, i) => {
    // toneMapped: false - яркий цвет на просвет остаётся насыщенным, а не выцветает к белому
    const face = new THREE.Mesh(new THREE.PlaneGeometry(6, 6), new THREE.MeshStandardMaterial({
      color: 0xffffff, map: paper.map, roughness: 1, metalness: 0, emissive: 0x000000, emissiveMap: paper.glow, emissiveIntensity: 0,
      toneMapped: false }));
    face.rotation.x = Math.PI / 2;                   // смотрит наружу, к -Y
    face.rotateZ(i * Math.PI / 2);                   // у каждого листка волокна легли по-своему
    face.position.set(x, WALL_Y + 1.05, LED_Z);      // прижата к стенке изнутри, края закрыты стенкой
    face.receiveShadow = true;
    const halo = new THREE.Mesh(new THREE.PlaneGeometry(16, 16), new THREE.MeshBasicMaterial({
      map: glowTex, blending: THREE.AdditiveBlending, depthWrite: false, transparent: true, toneMapped: false }));
    halo.rotation.x = Math.PI / 2;                   // лежит на передней стенке
    halo.position.set(x, WALL_Y - 0.25, LED_Z);
    const floor = new THREE.Mesh(new THREE.PlaneGeometry(22, 30), new THREE.MeshBasicMaterial({
      map: glowTex, blending: THREE.AdditiveBlending, depthWrite: false, transparent: true, toneMapped: false }));
    floor.position.set(x, WALL_Y - 9, -12.95);       // на столе перед стенкой
    halo.visible = floor.visible = false;
    dev.add(face, halo, floor);
    return { face, halo, floor, sig: '' };
  });

  // ---------- что горит на ленте: как render() в прошивке ----------
  // Картинка платы (узоры крутятся здесь, как на плате), номер страницы после смены страницы, эффект нажатия поверх всего.
  // Яркость - как у ленты (настройка «Яркость»), выравнивание цветов и баланс белого не нужны: они правят железо, не цвет
  const strip: { leds: LedLook[]; dots: number[]; pageUntil: number; pageMs: number; bri: number; fx: string; fxColor: RGB; fxMs: number; press: { at: number; key: number } | null } =
    { leds: [], dots: [], pageUntil: 0, pageMs: 1500, bri: 1, fx: 'off', fxColor: [255, 255, 255], fxMs: 400, press: null };
  const tmpColor = new THREE.Color();
  function stepStrip(now: number) {
    let busy = false;
    let cols: RGB[];
    if (strip.pageUntil > now) { cols = strip.dots.map(rgb); busy = true; }
    else {
      cols = strip.leds.map((l, i) => ledColor(l, i, now));
      busy = strip.leds.some(l => l.pat);
    }
    while (cols.length < LED_X.length) cols.push([0, 0, 0]);
    const p = strip.press;
    if (p) {
      const t = now - p.at;
      if (strip.fx === 'off' || t >= strip.fxMs) strip.press = null;
      else { cols = pressColors(cols, strip.fx, strip.fxColor, strip.fxMs, t, p.key); busy = true; }
    }
    cols.forEach((c, i) => lightLed(leds[i]!, c));
    return busy;
  }
  function lightLed(l: (typeof leds)[number], [r, g, b]: RGB) {
    const m = Math.max(r, g, b);
    const level = (m / 255) * strip.bri;
    const sig = m < 1 || level < 0.003 ? 'off' : r + ',' + g + ',' + b + ',' + strip.bri;
    if (sig === l.sig) return;
    l.sig = sig;
    const lit = sig !== 'off';
    l.halo.visible = l.floor.visible = lit;
    if (!lit) { l.face.material.emissiveIntensity = 0; l.face.material.color.setScalar(0.42); return; }
    const s = Math.sqrt(level);                      // глазом: тусклый светодиод всё равно заметно светится
    tmpColor.setRGB(r / m, g / m, b / m, THREE.SRGBColorSpace);
    l.face.material.emissive.copy(tmpColor);
    l.face.material.emissiveIntensity = 0.3 + 1.5 * s;
    l.face.material.color.setScalar(Math.max(0.02, 0.42 - 0.9 * s));     // свет изнутри перебивает белизну бумаги
    l.halo.material.color.copy(tmpColor);
    l.floor.material.color.copy(tmpColor);
    l.halo.material.opacity = Math.min(1, 0.08 + 1.05 * s);
    l.floor.material.opacity = 0.8 * s;
  }

  // ================================================ // КАМЕРА
  // Положение камеры - это углы (az, pol), угол обзора fov, половина видимой высоты size (мм), точка взгляда t
  // и сдвиг картинки o (px), который ставит устройство в середину свободного места
  const cam = new THREE.PerspectiveCamera(24, 1, 5, 4000);
  let W = 1, H = 1;
  let free: Free = { l: 0, t: 0, r: 0, b: 0 };             // сколько пикселей с каждого края занято панелями
  let viewName: ViewName = 'home';
  let now3: Cam | null = null;                                   // где камера сейчас
  let goal: Cam | null = null;                                   // куда вписан текущий ракурс
  let tween: { from: Cam; to: Cam; at: number; ms: number } | null = null, touched = false;                 // touched - камеру повернули мышью
  const spin = { az: 0, pol: 0 };                    // докручивание после броска мышью
  const corner = new THREE.Vector3(), eye = new THREE.Vector3(), UP = new THREE.Vector3(0, 1, 0);

  function aim(c: THREE.PerspectiveCamera, s: Cam) {
    const dist = s.size / Math.tan(THREE.MathUtils.degToRad(s.fov / 2));
    const sp = Math.sin(s.pol), cp = Math.cos(s.pol);
    eye.set(s.tx + dist * sp * Math.sin(s.az), s.ty + dist * cp, s.tz + dist * sp * Math.cos(s.az));
    c.fov = s.fov;
    c.near = Math.max(1, dist - 400);
    c.far = dist + 900;
    c.aspect = W / H;
    c.position.copy(eye);
    // ровно сверху вектор «вверх» совпал бы со взглядом - берём направление от ленты вглубь
    c.up.copy(s.pol < 0.02 ? corner.set(-Math.sin(s.az), 0, -Math.cos(s.az)) : UP);
    c.lookAt(s.tx, s.ty, s.tz);
    if (s.ox || s.oy) c.setViewOffset(W, H, -s.ox, -s.oy, W, H); else c.clearViewOffset();
    c.updateProjectionMatrix();
    c.updateMatrixWorld();
    rig.rotation.y = s.az * 0.85;
  }
  const probe = new THREE.PerspectiveCamera();
  // Вписать ракурс в свободное место: подобрать размер так, чтобы box занял нужную долю, и сдвинуть его в середину
  function fitView(name: ViewName): Cam {
    const v = VIEWS[name], [a, b] = v.box as [number[], number[]];
    const fw = Math.max(60, W - free.l - free.r), fh = Math.max(60, H - free.t - free.b);
    const s: Cam = { az: v.az, pol: v.pol, fov: v.fov, size: 40, tx: (a[0] + b[0]) / 2, ty: (a[1] + b[1]) / 2, tz: (a[2] + b[2]) / 2, ox: 0, oy: 0 };
    const bounds = () => {
      aim(probe, s);
      let x0 = 1e9, x1 = -1e9, y0 = 1e9, y1 = -1e9;
      for (let i = 0; i < 8; i++) {
        corner.set(i & 1 ? b[0] : a[0], i & 2 ? b[1] : a[1], i & 4 ? b[2] : a[2]).project(probe);
        const x = (corner.x + 1) / 2 * W, y = (1 - corner.y) / 2 * H;
        x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y);
      }
      return [x0, x1, y0, y1];
    };
    for (let i = 0; i < 12; i++) {
      const [x0, x1, y0, y1] = bounds();
      s.size *= Math.max((x1 - x0) / (fw * v.fill[0]), (y1 - y0) / (fh * v.fill[1]));
    }
    const [x0, x1, y0, y1] = bounds();
    s.ox = free.l + fw / 2 - (x0 + x1) / 2;
    s.oy = free.t + fh / 2 - (y0 + y1) / 2;
    return s;
  }
  const ease = (t: number) => t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  function go(to: Cam, ms: number) {
    spin.az = spin.pol = 0;
    if (!now3 || !ms || CALM || W < 2) { now3 = { ...to }; tween = null; invalidate(); return; }
    const from = { ...now3 };
    from.az = to.az + Math.atan2(Math.sin(from.az - to.az), Math.cos(from.az - to.az));   // поворачивать кратчайшим путём
    tween = { from, to: { ...to }, at: performance.now(), ms };
    invalidate();
  }
  function stepCamera(now: number) {
    if (!now3) return false;
    if (tween) {
      const t = Math.min(1, (now - tween.at) / tween.ms), k = ease(Math.max(0, t));
      for (const p of Object.keys(tween.to) as (keyof Cam)[]) now3[p] = tween.from[p] + (tween.to[p] - tween.from[p]) * k;
      now3.size = Math.exp(Math.log(tween.from.size) + (Math.log(tween.to.size) - Math.log(tween.from.size)) * k);
      if (t >= 1) tween = null;
      return true;
    }
    if (Math.abs(spin.az) + Math.abs(spin.pol) > 0.0004) {
      turn(spin.az, spin.pol);
      spin.az *= 0.88; spin.pol *= 0.88;
      return true;
    }
    return false;
  }
  function turn(daz: number, dpol: number) {
    if (!now3) return;
    now3.az += daz;
    now3.pol = THREE.MathUtils.clamp(now3.pol + dpol, 0.03, 1.38);   // не под стол
    if (viewName === 'top' && now3.fov < 20) return;
    touched = true;
  }

  // ---------- размер ----------
  function refit() {
    const old = goal;
    goal = fitView(viewName);
    if (!now3) { now3 = { ...goal }; return; }
    if (tween) { tween.to = { ...goal }; return; }
    if (!touched || !old) { now3 = { ...goal }; return; }
    now3.size *= goal.size / old.size;               // повернули руками - поворот оставить, остальное вписать заново
    now3.ox = goal.ox; now3.oy = goal.oy;
  }
  function resize() {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) return;       // вкладка скрыта
    W = r.width; H = r.height;
    renderer.setDrawingBufferSize(W, H, pixelRatio(W, H));   // размер на экране задаёт CSS
    refit();
    // размер холста сбрасывает картинку: рисуем сразу, иначе при растягивании окна мелькает пустота
    cancelAnimationFrame(raf); raf = 0;
    frame();
  }

  // ---------- рисовать только когда что-то меняется ----------
  let raf = 0, last = 0, shown = false;
  function invalidate() { if (!raf) raf = requestAnimationFrame(frame); }
  function frame() {
    raf = 0;
    if (W < 2 || !now3) return;                      // элемент ещё не в окне - рисовать некуда (нарисуем, когда встанет)
    const t = performance.now();
    const dt = last ? Math.min((t - last) / 1000, 0.1) : 0.016;
    last = t;
    let busy = stepCamera(t);
    aim(cam, now3);
    aimBeam();
    busy = stepGhost(dt, t) || busy;
    busy = stepCable(dt) || busy;
    for (const k of keys) busy = stepKey(k, dt) || busy;
    busy = stepStrip(t) || busy;                     // узоры и эффекты ленты крутятся, пока они есть
    // под панелями ничего не видно - там и не рисуем: на широком окне это половина работы
    renderer.setScissor(Math.floor(free.l), 0, Math.max(1, Math.ceil(W - free.l - free.r)), H);
    renderer.setScissorTest(true);
    renderer.render(scene, cam);
    if (!shown) { shown = true; el.classList.remove('shot'); }   // живой кадр есть - снимок больше не нужен
    if (busy || drag) { invalidate(); clearTimeout(shotTimer); } else { last = 0; snapshotLater(); }
  }

  // ---------- корпус на просвет: видно плату, она дышит светом, пока её прошивают ----------
  let flashing = false;
  function stepGhost(dt: number, t: number) {
    const to = VIEWS[viewName].xray ? 1 : 0;
    const was = ghost.value;
    ghost.value += (to - was) * Math.min(1, dt * 5);
    if (Math.abs(to - ghost.value) < 0.004) ghost.value = to;
    const on = ghost.value > 0;
    if (esp && esp.visible !== on) {
      esp.visible = on;
      for (const m of plastics) m.transparent = on;   // шейдер тот же (SEE_THROUGH): меняется только порядок отрисовки
    }
    // почти непрозрачный корпус обязан писать глубину, иначе сквозь стенку проступает нутро
    if (on || was) for (const m of plastics) m.depthWrite = ghost.value < 0.4;
    if (on || was) {
      for (const o of solid) o.castShadow = ghost.value < 0.5;
      const ink = 1 - 0.82 * ghost.value;              // цвет уже умножен на прозрачность - гасим и его
      markInk = ink;
      for (const k of keys) { k.decal.material.opacity = ink; k.decal.material.color.setScalar(Math.pow(ink, 2.2)); paintMarks(k); }
      espMat.opacity = ghost.value;
      espMat.emissiveIntensity = flashing ? 0.55 + 0.45 * Math.sin(t / 220) : 0;
    }
    return ghost.value !== to || (on && flashing);
  }

  // нажатая кнопка уходит вниз и светится акцентом; удержание - ярче; выбранная - чуть подсвечена
  function stepKey(k: Key, dt: number) {
    const s: Partial<KeyFace> = k.info || {};
    const travel = s.down || s.held ? TRAVEL : 0;
    const glow = s.held ? 0.85 : s.down ? 0.6 : s.selected ? 0.012 : k.hover ? 0.04 : 0;
    const speed = travel > k.travel ? 40 : 18;       // вниз - быстро, как настоящая кнопка
    k.travel += (travel - k.travel) * Math.min(1, dt * speed);
    k.glow += (glow - k.glow) * Math.min(1, dt * 22);
    if (Math.abs(travel - k.travel) < 0.005) k.travel = travel;
    if (Math.abs(glow - k.glow) < 0.002) k.glow = glow;
    k.mesh.position.z = -k.travel;
    const m = k.mesh.material;
    m.emissive.copy(s.down || s.held || s.selected ? ACCENT : WHITE);
    m.emissiveIntensity = k.glow;
    return k.travel !== travel || k.glow !== glow;
  }

  // ---------- мышь: щелчок - выбрать кнопку, потянуть - повернуть, колесо или щипок - ближе ----------
  const ray = new THREE.Raycaster(), ptr = new THREE.Vector2();
  const meshes = keys.map(k => k.mesh);
  const cv = renderer.domElement;
  cv.style.touchAction = 'none';
  function pick(e: MouseEvent): number {
    const r = cv.getBoundingClientRect();
    ptr.set(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1);
    ray.setFromCamera(ptr, cam);
    const hit = ray.intersectObjects(meshes, true)[0];
    return hit ? hit.object.userData.k : 0;
  }
  let drag: { x: number; y: number; x0: number; y0: number; t: number; moved: boolean; pinch: number; last?: number } | null = null;
  const fingers = new Map<number, { x: number; y: number }>();
  const spread = () => { const [p, q] = [...fingers.values()]; return Math.hypot(p!.x - q!.x, p!.y - q!.y); };
  const zoom = (k: number) => {
    if (!now3 || !goal) return;
    now3.size = THREE.MathUtils.clamp(now3.size * k, goal.size * 0.4, goal.size * 2.2);
    touched = true;
    tween = null;
    invalidate();
  };
  cv.addEventListener('pointerdown', e => {
    if (!now3) return;
    cv.setPointerCapture(e.pointerId);
    fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
    spin.az = spin.pol = 0;
    drag = { x: e.clientX, y: e.clientY, x0: e.clientX, y0: e.clientY, t: performance.now(), moved: false, pinch: fingers.size === 2 ? spread() : 0 };
  });
  cv.addEventListener('pointermove', e => {
    if (drag && fingers.has(e.pointerId)) {
      fingers.set(e.pointerId, { x: e.clientX, y: e.clientY });
      if (fingers.size === 2) {
        const s = spread();
        if (drag.pinch) zoom(drag.pinch / s);
        drag.pinch = s;
        drag.moved = true;
        return;
      }
      if (!drag.moved && Math.hypot(e.clientX - drag.x0, e.clientY - drag.y0) <= 5) return;
      drag.moved = true;
      if (viewName === 'top') return;                // сверху - плоский вид, не крутится
      tween = null;
      cv.style.cursor = 'grabbing';
      spin.az = -(e.clientX - drag.x) * 0.0075;
      spin.pol = -(e.clientY - drag.y) * 0.006;
      turn(spin.az, spin.pol);
      drag.x = e.clientX; drag.y = e.clientY; drag.last = performance.now();
      invalidate();
      return;
    }
    const k = pick(e);
    cv.style.cursor = k ? 'pointer' : viewName === 'top' ? 'default' : 'grab';
    for (const key of keys) {
      const on = key.mesh.userData.k === k;
      if (key.hover !== on) { key.hover = on; invalidate(); }
    }
  });
  const lift = (e: PointerEvent) => {
    fingers.delete(e.pointerId);
    const d = drag;
    if (!d || fingers.size) return;
    drag = null;
    if (performance.now() - (d.last || 0) > 60) spin.az = spin.pol = 0;   // остановился и отпустил - без докручивания
    else { spin.az = THREE.MathUtils.clamp(spin.az * 0.6, -0.05, 0.05); spin.pol = THREE.MathUtils.clamp(spin.pol * 0.4, -0.02, 0.02); }
    cv.style.cursor = 'grab';
    invalidate();
    // щелчок, а не поворот: мышь почти не сдвинулась
    if (e.type !== 'pointerup' || d.moved || performance.now() - d.t > 600) return;
    const k = pick(e);
    if (k && api.onPick) api.onPick(k);
  };
  cv.addEventListener('pointerup', lift);
  cv.addEventListener('pointercancel', lift);
  cv.addEventListener('pointerleave', () => { for (const key of keys) key.hover = false; invalidate(); });
  cv.addEventListener('wheel', e => {
    // окно узкое и само листается - колесо оставляем странице, приближает Ctrl/⌘ + колесо
    const d = document.scrollingElement!;
    if (!now3 || (d.scrollHeight > d.clientHeight + 2 && !(e.ctrlKey || e.metaKey))) return;
    e.preventDefault();
    zoom(Math.exp((e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY) * (e.ctrlKey ? 0.008 : 0.0014)));
  }, { passive: false });
  cv.addEventListener('dblclick', e => { if (!pick(e)) api.resetView(); });

  // ================================================ // ЧТО ОКНО МЕНЯЕТ
  const api: DeckView = {
    el,
    onPick: null,
    onSnapshot: null,
    /** нужен ли снимок кадра сейчас (функция окна); нет - вид его и не снимает */
    shotWanted: null,
    /** снять кадр для следующего запуска сейчас (окно прячут), если он изменился - ответ придёт в onSnapshot. Обещание - снят и отдан */
    async snapshot() { await snapshot(); },
    /** ракурс: home, top, strip, usb, inside (см. VIEWS) */
    setView(name, ms = 850) {
      const to: ViewName = name in VIEWS ? name as ViewName : 'home';
      if (to === viewName && goal) return;
      viewName = to;
      touched = false;
      if (W < 2) return;
      goal = fitView(to);
      go(goal, shown ? ms : 0);
    },
    /** сколько места с каждого края занимают панели, px. ms - за сколько переехать, 0 - сразу */
    setFree(f, ms = 0) {
      if ((['l', 't', 'r', 'b'] as const).every(k => Math.abs(f[k] - free[k]) < 1)) return;
      free = f;
      if (W < 2) return;
      if (!ms) { refit(); invalidate(); return; }
      goal = fitView(viewName);
      touched = false;
      go(goal, ms);
    },
    /** вернуть камеру как была */
    resetView() { touched = false; goal = fitView(viewName); go(goal, 500); },
    /** виден ли компьютеру порт платы: нет - кабель вынут */
    setPlugged(on) { plugged = !!on; invalidate(); },
    /** плату прошивают: на просвет она пульсирует */
    setFlashing(on) { flashing = !!on; invalidate(); },
    /** кнопки 1..6: {n, title, icon, glyph, img, menu, empty, selected, down, held}; img - загруженный логотип программы */
    setKeys(list) {
      list.forEach((info, i) => {
        const k = keys[i];
        if (!k) return;
        k.info = info;
        drawLabel(k);
        paintMarks(k);
      });
      invalidate();
    },
    /** лента 1..5, как её рисует плата: {c1, c2, pat, ms} (status.leds) или просто 0xRRGGBB. Пусто - платы нет, всё погашено */
    setLeds(list) {
      strip.leds = (list || []).map(l => typeof l === 'number' ? { c1: l, c2: 0, pat: 0, ms: 1000 } : l);
      invalidate();
    },
    /** точки страниц (status.dots): плата показывает их pageShowMs после смены страницы */
    setDots(list) { strip.dots = list || []; },
    /** сменилась страница - плата на время показывает её номер */
    showPage() {
      strip.pageUntil = performance.now() + strip.pageMs;
      invalidate();
    },
    /** настройки ленты из config.device: brightness, pressFx, pressColor, pressMs, pageShowMs */
    setStripOptions(d) {
      strip.bri = (d.brightness ?? 255) / 255;
      strip.fx = d.pressFx || 'off';
      strip.fxColor = rgb(parseInt(String(d.pressColor || '#ffffff').slice(1), 16));
      strip.fxMs = Math.max(100, d.pressMs || 400);
      strip.pageMs = d.pageShowMs ?? 1500;
      for (const l of leds) l.sig = '';
      invalidate();
    },
    /** нажали кнопку k на плате: плата сама рисует эффект нажатия - повторяем его */
    press(k) {
      if (strip.fx === 'off') return;
      strip.press = { at: performance.now(), key: k };
      invalidate();
    },
    /** цвета деталей: {case: '#rrggbb', keys: ['#rrggbb' ×6]} */
    setLook(look) {
      caseMat.color.set(look.case);
      // подпись перерисуется, только если колпачок стал из тёмного светлым или наоборот (цвет текста)
      keys.forEach((k, i) => { k.mesh.material.color.set(look.keys[i]); drawLabel(k); });
      invalidate();
    },
    /** вид готов и стоит в окне: показать. Первый раз камера плавно подлетает, если нет снимка прошлого раза */
    show() {
      resize();
      if (!shot && !CALM) {
        const g = goal!;
        now3 = { ...g, az: g.az - 0.55, pol: Math.min(1.3, g.pol + 0.35), size: g.size * 1.22 };
        go(g, 1300);
      }
      ro.observe(el);
    },
  };
  const ro = new ResizeObserver(() => resize());

  // ---------- подпись на колпачке ----------
  // Значок действия (или само сочетание клавиш крупно) и подпись под ним. Светлая на тёмном колпачке, тёмная на светлом.
  // Перерисовывается, только если что-то поменялось
  function drawLabel(k: Key) {
    const s = k.info;
    if (!s) return;
    const light = luminance(k.mesh.material.color) > 0.3;
    const sig = JSON.stringify([s.n, s.title, s.icon, s.glyph, s.img ? s.img.src.length + s.img.src.slice(-32) : '', s.menu, s.empty, light]);   // выбор и удержание - не здесь (paintMarks)
    if (sig === k.drawn) return;
    k.drawn = sig;
    const ctx = k.canvas.getContext('2d')!, S = 512, R = LABEL_R;
    const ink = light ? '20,22,24' : '255,255,255';
    ctx.clearRect(0, 0, S, S);
    if (s.menu) {                                    // кнопка меню - в косую полоску
      ctx.save();
      roundRect(ctx, 0, 0, S, S, R);
      ctx.clip();
      ctx.strokeStyle = `rgba(${ink},.07)`;
      ctx.lineWidth = 22;
      for (let x = -S; x < S * 2; x += 64) { ctx.beginPath(); ctx.moveTo(x, 0); ctx.lineTo(x - S, S); ctx.stroke(); }
      ctx.restore();
    }
    ctx.textBaseline = 'alphabetic';
    ctx.textAlign = 'left';
    ctx.fillStyle = `rgba(${ink},.5)`;              // у выбранной поверх - номер акцентом (mark)
    ctx.font = `700 60px ${FONT}`;
    ctx.fillText(String(s.n), 48, 98);
    if (s.empty) {                                   // пусто - тонкий плюс: сюда можно что-то назначить
      ctx.strokeStyle = `rgba(${ink},.34)`;
      ctx.lineWidth = 16;
      ctx.lineCap = 'round';
      ctx.beginPath();
      ctx.moveTo(S / 2 - 52, S / 2); ctx.lineTo(S / 2 + 52, S / 2); ctx.moveTo(S / 2, S / 2 - 52); ctx.lineTo(S / 2, S / 2 + 52);
      ctx.stroke();
      k.tex.needsUpdate = true;
      return;
    }
    ctx.textAlign = 'center';
    const maxW = S - 76;
    const { size, lines } = layoutTitle(ctx, s.title || '', maxW);
    const lh = size * 1.02, block = lines.length * lh;
    const art = !lines.length ? 230 : lines.length > 1 ? 150 : 184;   // высота значка
    const gap = lines.length ? 26 : 0, top = Math.max(84, (S - art - gap - block) / 2 + 14);
    ctx.fillStyle = ctx.strokeStyle = `rgb(${ink})`;
    if (s.glyph) {
      let g = art * 0.92;
      do { ctx.font = `700 ${g}px ${FONT}`; g -= 6; } while (ctx.measureText(s.glyph).width > maxW && g > 50);
      ctx.fillText(s.glyph, S / 2, top + art / 2 + g * 0.36);
    } else if (s.img) {                              // логотип программы (Raycast, Claude Code) - своим цветом
      const z = art * 0.92;
      ctx.drawImage(s.img, S / 2 - z / 2, top + art / 2 - z / 2, z, z);
    } else if (s.icon) {
      ctx.save();
      ctx.translate(S / 2 - art / 2, top);
      ctx.scale(art / 24, art / 24);
      ctx.lineWidth = 1.9;
      ctx.lineCap = ctx.lineJoin = 'round';
      ctx.stroke(new Path2D(s.icon));
      ctx.restore();
    }
    ctx.font = titleFont(size);
    lines.forEach((t, i) => ctx.fillText(t, S / 2, top + art + gap + lh * (i + 0.8)));
    k.tex.needsUpdate = true;
  }
  // Номер кнопки акцентом - наклейка поверх подписи (mark), видна у выбранной. Рисуется раз (и после загрузки шрифта)
  // и сразу уходит в видеокарту: иначе первый выбор каждой кнопки грузил бы её посреди нажатия
  function drawNumber(k: Key) {
    const g = k.num.image.getContext('2d')!;
    g.clearRect(0, 0, 512, 512);
    g.textBaseline = 'alphabetic';
    g.textAlign = 'left';
    g.fillStyle = '#ffffff';                         // цвет - у материала
    g.font = `700 60px ${FONT}`;
    g.fillText(String(k.mesh.userData.k), 48, 98);   // там же, где номер на подписи
    k.num.needsUpdate = true;
  }
  // Рамка и номер выбранной (акцент) или удерживаемой (белая рамка) кнопки: только включить и покрасить
  let markInk = 1;                                   // на просвет наклейки бледнеют (stepGhost)
  function paintMarks(k: Key) {
    const s: Partial<KeyFace> = k.info || {}, fade = Math.pow(markInk, 2.2);   // цвет уже умножен на прозрачность - гасим и его
    k.frame.visible = !!(s.selected || s.held);
    k.mark.visible = !!(s.selected && !s.held);
    k.frame.material.color.copy(s.held ? WHITE : ACCENT).multiplyScalar(fade);
    k.mark.material.color.copy(ACCENT).multiplyScalar(fade);
    k.frame.material.opacity = k.mark.material.opacity = markInk;
  }
  fontLoading.then(() => { for (const k of keys) { k.drawn = ''; drawLabel(k); drawNumber(k); renderer.initTexture(k.num); } invalidate(); });

  // ---------- снимок для следующего запуска: только общий вид или «сверху» ----------
  // Снимок - это чтение кадра с видеокарты и JPEG: 35-100 мс, окно на это время замирает. Раньше он снимался через
  // 1.5 с покоя после каждой остановки камеры, на любой вкладке, - и окно дёргалось. Теперь: когда окно прячут
  // (snapshot() из окна: его не видно - и рывка не видно), а в покое - только первый раз за запуск, чтобы снимок был,
  // даже если окно так и не закроют. И только если он нужен окну (shotWanted) и картинка не та, что в прошлом снимке
  let shotTimer = 0, shotSig = '';
  const SHOT_MAX = 1600;                             // px по длинной стороне: это заглушка на долю секунды при запуске
  const looks = () => [viewName, W, H, free.l, free.r, plugged, caseMat.color.getHex(),
    ...keys.map(k => k.drawn + k.mesh.material.color.getHex() + (k.frame.visible ? (k.mark.visible ? 's' : 'h') : '')),
    ...leds.map(l => l.sig)].join('|');
  async function snapshot(): Promise<void> {
    clearTimeout(shotTimer);
    if (!api.onSnapshot || !now3 || W < 2 || H < 2 || touched || tween || !(viewName === 'home' || viewName === 'top')) return;
    if (api.shotWanted && !api.shotWanted()) return;
    const sig = looks();
    if (sig === shotSig) return;                     // такой кадр уже снят
    aim(cam, now3);
    renderer.render(scene, cam);                     // и сразу снять: буфер кадра живёт только до конца этой задачи
    const k = Math.min(1, SHOT_MAX / Math.max(W, H)), w = Math.round(W), h = Math.round(H);
    const c = document.createElement('canvas');
    c.width = Math.round(W * k);
    c.height = Math.round(H * k);
    const g = c.getContext('2d')!;
    g.fillStyle = getComputedStyle(el).backgroundColor;   // JPEG без прозрачности: подложить цвет стола
    g.fillRect(0, 0, c.width, c.height);
    g.drawImage(renderer.domElement, 0, 0, c.width, c.height);
    shotSig = sig;
    const view = viewName, put = (url: string) => { try { api.onSnapshot!(url, view, w, h); } catch (e) { /* нет места - обойдёмся без снимка */ } };
    // JPEG - не в этой задаче, где можно: Chrome сжимает его в фоне, WebKit - не дольше, чем toDataURL
    if (!c.toBlob) return put(c.toDataURL('image/jpeg', 0.86));
    return new Promise<void>(done => c.toBlob(b => {
      if (!b) return done();
      const fr = new FileReader();
      fr.onload = () => { put(fr.result as string); done(); };
      fr.onerror = () => done();
      fr.readAsDataURL(b);
    }, 'image/jpeg', 0.86));
  }
  function snapshotLater() {
    clearTimeout(shotTimer);
    if (!shotSig) shotTimer = setTimeout(snapshot, 1500);
  }

  // Анизотропная фильтрация всем текстурам (подписи, бумага ленты, стол, оплётка провода): под углом они остаются
  // чёткими, а не расплываются вдоль взгляда. Ставится до первой отрисовки: видеокарта получает её вместе с текстурой.
  // Зерну пластика (без текстур, в шейдере) - своя такая же, см. GRAIN_APPLY
  const aniso = renderer.capabilities.getMaxAnisotropy();
  scene.traverse(o => {
    const mat = (o as THREE.Mesh).material;
    for (const m of ([] as THREE.Material[]).concat(mat || [])) {
      for (const k of ['map', 'emissiveMap', 'bumpMap', 'alphaMap']) {
        const t = (m as unknown as Record<string, THREE.Texture | null | undefined>)[k];
        if (t) t.anisotropy = aniso;
      }
    }
  });
  // рамка и номера видны не сразу (у выбранной кнопки) - в видеокарту их сейчас, а не при первом выборе посреди нажатия
  for (const t of [frameTex, ...keys.map(k => k.num)]) renderer.initTexture(t);

  // шейдеры - заранее, а не на первом кадре: окно открывается без рывка
  now3 = { ...VIEWS.home, size: 60, tx: 0, ty: 12, tz: 0, ox: 0, oy: 0 };
  aim(cam, now3);
  // плата ESP32 видна только на просвет, а скрытое three.js не собирает: её шейдер - тоже сейчас, а не при первом
  // щелчке по «Прошивке»
  if (esp) esp.visible = true;
  try { await renderer.compileAsync(scene, cam); } catch (e) { /* соберутся на первом кадре */ }
  // И по кадру на просвет и как обычно, пока холст ещё не в окне: плата, прозрачный проход и тени уходят в видеокарту
  // сейчас. Иначе первый щелчок по «Прошивке» дёргал окно
  const xray = (on: boolean) => {
    ghost.value = on ? 1 : 0;
    if (esp) esp.visible = on;
    for (const m of plastics) { m.transparent = on; m.depthWrite = !on; }
    for (const o of solid) o.castShadow = !on;
    renderer.render(scene, cam);
  };
  for (const on of [true, false]) try { xray(on); } catch (e) { /* не вышло - нарисуется при показе; вид всё равно вернётся в обычный */ }
  now3 = null;
  bench.__onDeck?.({ renderer, scene, lamp, keys, cam });
  return api;
}

// ================================================ // ЛЕНТА КАК В ПРОШИВКЕ
// Те же формулы, что drawLeds() и drawPress() в firmware/src/Effects.cpp (номера узоров - enum Pattern там же).
// Поменял эффекты в прошивке - поменяй и здесь, иначе окно покажет не то, что лента
const N = 5, TAIL = 2;
const rgb = (c: number): RGB => [(c >> 16) & 255, (c >> 8) & 255, c & 255];
const blend = (a: RGB, b: RGB, k: number): RGB => a.map((v, i) => v + (b[i]! - v) * k / 255) as RGB;           // k 0..255, как blend() FastLED
const cubicwave = (x: number) => { const t = x < 0.5 ? 2 * x : 2 - 2 * x; return t * t * (3 - 2 * t); };   // cubicwave8, x 0..1
// Цвет светодиода i в момент now: узор l.pat с периодом l.ms. У одинаковых периодов фаза общая, как на плате
function ledColor(l: LedLook, i: number, now: number): RGB {
  const c1 = rgb(l.c1), c2 = rgb(l.c2 || 0), ms = Math.max(50, l.ms || 1000), t = now % ms;
  switch (l.pat) {
    case 1: return t < ms / 2 ? c1 : c2;                                  // мигает
    case 2: return blend(c2, c1, 255 * cubicwave(t / ms));                // дышит
    case 3: return t < Math.max(ms / 10, 20) ? c1 : c2;                   // вспышка
    case 4: {                                                              // бегущие огни: голова за период обегает ленту
      const d = ((t / ms * N - i) % N + N) % N;                            // насколько светодиод позади головы
      return blend(c2, c1, d < TAIL ? 255 * (1 - d / TAIL) : 0);
    }
    default: return c1;
  }
}
// Кнопки на корпусе [1][2][3] / [4][5][6]: столбец кнопки - место на ленте (левый край, середина, правый край)
function pressColors(cols: RGB[], fx: string, color: RGB, ms: number, t: number, key: number): RGB[] {
  const fade = 1 - t / ms, place = ((key - 1) % 3) * (N - 1) / 2;
  return cols.map((c, i) => {
    let k = 0;
    if (fx === 'flash') k = fade;
    else if (fx === 'run') { const d = t * (N + TAIL) / ms - i; if (d >= 0 && d < TAIL) k = 1 - d / TAIL; }
    else if (fx === 'wave') { const d = Math.abs(Math.abs(i - place) - t * N / ms); if (d < 1) k = (1 - d) * fade; }
    return k > 0 ? blend(c, color, 255 * k) : c;
  });
}

// Плотная белая бумага: волокна и неровная плотность. map - как она выглядит при свете комнаты,
// glow - как светится на просвет: ярче посередине, где светодиод, и с облаками плотности
function paperTextures() {
  const S = 256;
  let seed = 7;
  const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const base = document.createElement('canvas');
  base.width = base.height = S;
  const g = base.getContext('2d')!;
  g.fillStyle = '#efebe2';
  g.fillRect(0, 0, S, S);
  const blobs = (ctx: CanvasRenderingContext2D, n: number, dark: string, light: string) => {
    for (let i = 0; i < n; i++) {
      const x = rnd() * S, y = rnd() * S, r = 14 + rnd() * 46;
      const grd = ctx.createRadialGradient(x, y, 0, x, y, r);
      grd.addColorStop(0, rnd() < 0.5 ? dark : light);
      grd.addColorStop(1, 'rgba(0,0,0,0)');
      ctx.fillStyle = grd;
      ctx.fillRect(x - r, y - r, r * 2, r * 2);
    }
  };
  blobs(g, 40, 'rgba(120,110,90,.07)', 'rgba(255,255,255,.12)');
  for (let i = 0; i < 900; i++) {                    // волокна
    const x = rnd() * S, y = rnd() * S, a = rnd() * Math.PI * 2, len = 5 + rnd() * 24;
    g.strokeStyle = rnd() < 0.55 ? `rgba(110,100,85,${0.05 + rnd() * 0.09})` : `rgba(255,255,255,${0.2 + rnd() * 0.3})`;
    g.lineWidth = 0.5 + rnd() * 0.9;
    g.beginPath();
    g.moveTo(x, y);
    g.quadraticCurveTo(x + Math.cos(a + 0.6) * len / 2, y + Math.sin(a + 0.6) * len / 2, x + Math.cos(a) * len, y + Math.sin(a) * len);
    g.stroke();
  }
  const px = g.getImageData(0, 0, S, S);             // мелкое зерно
  for (let i = 0; i < px.data.length; i += 4) {
    const n = (rnd() - 0.5) * 14;
    px.data[i] += n; px.data[i + 1] += n; px.data[i + 2] += n;
  }
  g.putImageData(px, 0, 0);

  const glow = document.createElement('canvas');
  glow.width = glow.height = S;
  const h = glow.getContext('2d')!;
  const grd = h.createRadialGradient(S / 2, S / 2, 0, S / 2, S / 2, S * 0.62);
  grd.addColorStop(0, '#ffffff');
  grd.addColorStop(0.45, '#b8b8b8');
  grd.addColorStop(1, '#5a5a5a');
  h.fillStyle = grd;
  h.fillRect(0, 0, S, S);
  blobs(h, 55, 'rgba(0,0,0,.16)', 'rgba(255,255,255,.10)');   // облака плотности: на просвет видны сильнее
  h.globalCompositeOperation = 'multiply';
  h.drawImage(base, 0, 0);                           // и те же волокна
  const tex = (c: HTMLCanvasElement) => { const t = new THREE.CanvasTexture(c); t.colorSpace = THREE.SRGBColorSpace; return t; };
  return { map: tex(base), glow: tex(glow) };
}

// ================================================ // ПЛАСТИК КАК НАПЕЧАТАН
// Матовый, без лака. Грани, что смотрят вверх (верх колпачков, рамка корпуса), шершавые, как от текстурного листа PEI:
// мелкое зерно и редкие блёстки - гладкие зёрна под своим углом, вспыхивают на свету. Зерно считается в шейдере
// по координатам детали (мм, Z вверх - так лежат вершины модели), без текстур и UV. Зерно мельче пикселя гаснет: иначе рябит
const GRAIN_DECL = `
varying vec3 vObjPos;
varying vec3 vObjNormal;
varying vec3 vTx;
varying vec3 vTy;`;
const GRAIN_FUNCS = GRAIN_DECL + `
uniform float uGhost;
float grainHash(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float grainNoise(vec2 p) {
  vec2 i = floor(p), f = fract(p), u = f * f * (3.0 - 2.0 * f);
  return mix(mix(grainHash(i), grainHash(i + vec2(1.0, 0.0)), u.x), mix(grainHash(i + vec2(0.0, 1.0)), grainHash(i + vec2(1.0, 1.0)), u.x), u.y);
}
float grainHeight(vec2 p) { return grainNoise(p / 0.30) * 0.6 + grainNoise(p / 0.13 + 17.0) * 0.4; }
vec2 grainSlope(vec2 p) {
  float e = 0.035;
  return vec2(grainHeight(p + vec2(e, 0.0)) - grainHeight(p - vec2(e, 0.0)),
              grainHeight(p + vec2(0.0, e)) - grainHeight(p - vec2(0.0, e))) / (2.0 * e);
}`;
// Зерно - с анизотропной фильтрацией, как у текстур: под углом пиксель накрывает на грани вытянутое пятно.
// Вдоль длинной стороны пятна берём до GRAIN_TAPS проб и усредняем, а гасим зерно по короткой стороне. Иначе (по длинной)
// дальняя часть верха под углом становилась гладкой, а одна проба на пятно рябила бы
const GRAIN_APPLY = `
{
  float up = smoothstep(0.6, 0.9, normalize(vObjNormal).z);
  roughnessFactor = min(1.0, roughnessFactor + up * 0.08);
  vec2 dx = dFdx(vObjPos.xy), dy = dFdy(vObjPos.xy);           // пятно пикселя на грани, мм
  float lx = length(dx), ly = length(dy);
  vec2 along = lx > ly ? dx : dy;
  const int GRAIN_TAPS = 6;
  float taps = clamp(ceil(max(lx, ly) / max(min(lx, ly), 1e-5)), 1.0, float(GRAIN_TAPS));
  float px = 1.41 * max(min(lx, ly), max(lx, ly) / taps);      // мм на пробу (1.41 - как прежний length(fwidth) прямо сверху)
  float fade = up * (1.0 - smoothstep(0.07, 0.28, px));
  if (fade > 0.001) {
    vec2 g = vec2(0.0), tilt = vec2(0.0);
    float shade = 0.0, glint = 0.0;
    for (int i = 0; i < GRAIN_TAPS; i++) {
      if (float(i) >= taps) break;
      vec2 p = vObjPos.xy + along * ((float(i) + 0.5) / taps - 0.5);
      g += grainSlope(p);
      shade += grainHeight(p * 1.7 + 5.0);
      vec2 c = floor(p / 0.15);
      if (grainHash(c + 71.0) > 0.94) {                        // блёстка: гладкое зерно под своим углом
        glint += 1.0;
        tilt += vec2(grainHash(c + 3.0) - 0.5, grainHash(c + 9.0) - 0.5);
      }
    }
    g /= taps; tilt /= taps; shade /= taps; glint /= taps;
    normal = normalize(normal - fade * 0.12 * (g.x * vTx + g.y * vTy));
    diffuseColor.rgb *= mix(1.0, 0.86 + 0.28 * shade, fade);    // зерно чуть светлее и темнее
    roughnessFactor = mix(roughnessFactor, 0.25, fade * glint);
    normal = normalize(normal + fade * 0.45 * (tilt.x * vTx + tilt.y * vTy));
  }
}`;
// на просвет: середина граней прозрачная, а края светлые - видно форму и то, что внутри
const GHOST_APPLY = `
if (uGhost > 0.0) {
  float edge = pow(1.0 - abs(dot(normalize(vViewPosition), normal)), 1.6);
  diffuseColor.rgb = mix(diffuseColor.rgb, vec3(0.82, 0.86, 0.9), uGhost * (0.25 + 0.6 * edge));
  diffuseColor.a *= mix(1.0, 0.07 + 0.5 * edge, uGhost);
}`;
// Под колпачком темно: сверху его закрывает колпачок, с боков - соседние. Тень от солнца там и так есть, а остальной свет
// (отражения комнаты, небо, контровой и передний) теней не даёт - без этого корпус переключателя светился бы под колпачком
// серой полосой. Темнее к верху, где ближе колпачок (Z модели)
const SHADE_APPLY = `
{
  float ao = mix(0.34, 0.06, smoothstep(${(PLATE_TOP + 0.2).toFixed(2)}, ${(PLATE_TOP + 3.0).toFixed(2)}, vObjPos.z));
  reflectedLight.indirectDiffuse *= ao;
  reflectedLight.indirectSpecular *= ao * ao;
  reflectedLight.directDiffuse *= mix(1.0, ao, 0.85);
  reflectedLight.directSpecular *= ao;
}`;
// Смешивание - сразу то же, что у прозрачного (NormalBlending), но заданное вручную (CustomBlending). Тогда переход
// на просвет (transparent) не меняет шейдер: three.js для обычного NormalBlending собирает две программы, непрозрачную
// и прозрачную, и вторая собиралась прямо в момент щелчка - окно замирало на секунду-две (WKWebView, холодный кэш).
// Непрозрачный пластик даёт альфу 1, и картинка та же
const SEE_THROUGH = { blending: THREE.CustomBlending, blendSrc: THREE.SrcAlphaFactor, blendDst: THREE.OneMinusSrcAlphaFactor,
  blendSrcAlpha: THREE.OneFactor, blendDstAlpha: THREE.OneMinusSrcAlphaFactor };
function plasticMaterial(color: string, ghost: { value: number }, roughness: number, grain: boolean, shade = false) {
  const m = new THREE.MeshStandardMaterial({ color, roughness, metalness: 0, ...SEE_THROUGH });
  m.onBeforeCompile = sh => {
    sh.uniforms.uGhost = ghost;
    sh.vertexShader = sh.vertexShader
      .replace('#include <common>', '#include <common>' + GRAIN_DECL)
      .replace('#include <begin_vertex>', `#include <begin_vertex>
        vObjPos = transformed;
        vObjNormal = objectNormal;
        vTx = normalize((modelViewMatrix * vec4(1.0, 0.0, 0.0, 0.0)).xyz);
        vTy = normalize((modelViewMatrix * vec4(0.0, 1.0, 0.0, 0.0)).xyz);`);
    sh.fragmentShader = sh.fragmentShader
      .replace('#include <common>', '#include <common>' + GRAIN_FUNCS)
      .replace('#include <normal_fragment_maps>', '#include <normal_fragment_maps>' + (grain ? GRAIN_APPLY : '') + GHOST_APPLY)
      .replace('#include <aomap_fragment>', '#include <aomap_fragment>' + (shade ? SHADE_APPLY : ''));
  };
  m.customProgramCacheKey = () => (grain ? 'printed-plastic-3' : 'molded-plastic-2') + (shade ? '-shade' : '');
  return m;
}
// корпус, рамка, дно, колпачки - напечатаны
const printedPlastic = (color: string, ghost: { value: number }) => plasticMaterial(color, ghost, 0.8, true);
// переключатели - литые: гладкие, чуть блестят, без зерна. shade - стоит под колпачком (SHADE_APPLY)
const moldedPlastic = (color: string, ghost: { value: number }, roughness = 0.42, shade = false) => plasticMaterial(color, ghost, roughness, false, shade);

// ================================================ // ПЕРЕКЛЮЧАТЕЛЬ
// Как MX: квадратная дырка 14×14 мм в корпусе. Сверху - корпус переключателя: юбка 15.6 мм с ровными стенками
// лежит на корпусе и закрывает дырку, выше стенки сходятся к верху 11.8 мм. Верх (Z 8.0) - внутри колпачка даже нажатого
// (низ колпачка 7.0, нажатый - 4.6, его верх - 9.13). Под корпусом - нижняя половина, видна только на просвет.
// Координаты SolidCraft относительно середины кнопки: мм, Z вверх
function switchGeometry() {
  const g = new Loft();
  // [полуширина, радиус углов, Z]
  g.ring([[7.8, 0.9, PLATE_TOP], [7.8, 0.9, PLATE_TOP + 0.75], [7.62, 0.8, PLATE_TOP + 0.95], [5.9, 0.7, PLATE_TOP + 5.0]], { top: true });
  g.ring([[6.9, 0.4, PLATE_TOP - 5.0], [6.9, 0.4, PLATE_TOP]], { top: true, bottom: true });   // в дырке и под корпусом
  return g.geometry();
}
// Шток - крестик под колпачком: 4.1 мм, перекладины 1.2 мм. Сидит в колпачке и ходит с ним
function stemGeometry() {
  const g = new Loft();
  for (const [w, d] of [[2.05, 0.6], [0.6, 2.05]]) {
    // прямоугольник без скругления: те же кольца, радиус - почти ноль, по осям разный размер
    g.ring([[w, 0.05, 6.0, d], [w, 0.05, 10.2, d]], { top: true, bottom: true });
  }
  return g.geometry();
}
// Тело «по этажам»: скруглённые прямоугольники на разных высотах, соседние соединены стенкой.
// Этаж: [полуширина по X, радиус углов, Z, полуширина по Y (по умолчанию как по X)]. Между стенками разного наклона - острое
// ребро (у каждой стенки свои вершины), вокруг по углам - гладко
type Floor = [number, number, number, number?];
class Loft {
  pos: number[] = [];
  nor: number[] = [];
  idx: number[] = [];
  outline([hx, r, z, hy = hx]: Floor) {
    const pts = [], SEG = 6;
    for (const [sx, sy, a0] of [[1, 1, 0], [-1, 1, 0.5], [-1, -1, 1], [1, -1, 1.5]]) {
      for (let j = 0; j <= SEG; j++) {
        const a = (a0 + 0.5 * j / SEG) * Math.PI;
        pts.push(new THREE.Vector3(sx * (hx - r) + r * Math.cos(a), sy * (hy - r) + r * Math.sin(a), z));
      }
    }
    return pts;
  }
  ring(levels: Floor[], { top = false, bottom = false } = {}) {
    const rings = levels.map(l => this.outline(l)), n = rings[0]!.length;
    const t = new THREE.Vector3(), u = new THREE.Vector3(), nrm = new THREE.Vector3();
    for (let s = 0; s + 1 < rings.length; s++) {
      const lo = rings[s]!, hi = rings[s + 1]!, base = this.pos.length / 3;
      for (const ring of [lo, hi]) {
        for (let j = 0; j < n; j++) {
          t.subVectors(ring[(j + 1) % n]!, ring[(j + n - 1) % n]!);   // вдоль контура, против часовой
          u.subVectors(hi[j]!, lo[j]!);                               // вверх по стенке
          nrm.crossVectors(t, u).normalize();                       // наружу
          this.pos.push(ring[j]!.x, ring[j]!.y, ring[j]!.z);
          this.nor.push(nrm.x, nrm.y, nrm.z);
        }
      }
      for (let j = 0; j < n; j++) {
        const a = base + j, b = base + (j + 1) % n, c = b + n, d = a + n;
        this.idx.push(a, b, c, a, c, d);
      }
    }
    if (top) this.cap(rings[rings.length - 1]!, 1);
    if (bottom) this.cap(rings[0]!, -1);
  }
  cap(ring: THREE.Vector3[], dir: number) {
    const base = this.pos.length / 3, n = ring.length;
    const mid = ring.reduce((s, p) => s.add(p), new THREE.Vector3()).divideScalar(n);
    this.pos.push(mid.x, mid.y, mid.z);
    this.nor.push(0, 0, dir);
    for (const p of ring) { this.pos.push(p.x, p.y, p.z); this.nor.push(0, 0, dir); }
    for (let j = 0; j < n; j++) {
      const a = base + 1 + j, b = base + 1 + (j + 1) % n;
      if (dir > 0) this.idx.push(base, a, b); else this.idx.push(base, b, a);
    }
  }
  geometry() {
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.Float32BufferAttribute(this.pos, 3));
    g.setAttribute('normal', new THREE.Float32BufferAttribute(this.nor, 3));
    g.setIndex(this.idx);
    g.computeBoundingSphere();
    return g;
  }
}

// ================================================ // УТИЛИТЫ
function luminance(c: THREE.Color) {
  return 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;   // c - в линейном пространстве
}
function roundRect(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}
// Подпись покрупнее, но целыми словами: сначала в одну строку, потом в две, потом мельче в три; слово не влезает и в самом мелком - режем
const titleFont = (size: number) => `700 ${size}px ${FONT}`;
function layoutTitle(ctx: CanvasRenderingContext2D, title: string, maxW: number): { size: number; lines: Lines } {
  for (const [rows, sizes] of [[1, [100, 92, 84, 76]], [2, [84, 76, 70, 64]], [3, [64, 58, 54]]] as [number, number[]][]) {
    for (const size of sizes) {
      ctx.font = titleFont(size);
      const lines = wrap(ctx, title, maxW, rows);
      if (!lines.cut && !lines.broken) return { size, lines };
    }
  }
  ctx.font = titleFont(54);
  return { size: 54, lines: wrap(ctx, title, maxW, 3) };
}
// По словам в несколько строк; не влезло - многоточие и lines.cut, слово пришлось резать по буквам - lines.broken
function wrap(ctx: CanvasRenderingContext2D, text: string, maxW: number, maxLines: number): Lines {
  const lines: string[] = [];
  let cur = '', broken = false;
  for (const word of text.split(/\s+/).filter(Boolean)) {
    const t = cur ? cur + ' ' + word : word;
    if (ctx.measureText(t).width <= maxW) { cur = t; continue; }
    if (cur) lines.push(cur);
    cur = word;
    while (ctx.measureText(cur).width > maxW && cur.length > 1) {   // одно длинное слово - режем по буквам
      let n = cur.length - 1;
      while (n > 1 && ctx.measureText(cur.slice(0, n)).width > maxW) n--;
      lines.push(cur.slice(0, n));
      cur = cur.slice(n);
      broken = true;
    }
  }
  if (cur) lines.push(cur);
  const out: Lines = lines.length > maxLines ? lines.slice(0, maxLines) : lines;
  if (lines.length > maxLines) {
    out[maxLines - 1] = ellipsis(ctx, out[maxLines - 1]! + '…', maxW);
    out.cut = true;
  }
  out.broken = broken;
  return out;
}
function ellipsis(ctx: CanvasRenderingContext2D, t: string, maxW: number) {
  if (ctx.measureText(t).width <= maxW) return t;
  let s = t.replace(/…$/, '');
  while (s.length && ctx.measureText(s + '…').width > maxW) s = s.slice(0, -1);
  return s + '…';
}
// Мягкое круглое пятно света: белое в середине, прозрачное к краю (цвет даёт материал)
function radialTexture() {
  const c = document.createElement('canvas');
  c.width = c.height = 128;
  const g = c.getContext('2d')!;
  const grd = g.createRadialGradient(64, 64, 0, 64, 64, 64);
  grd.addColorStop(0, 'rgba(255,255,255,1)');
  grd.addColorStop(0.25, 'rgba(255,255,255,.55)');
  grd.addColorStop(0.6, 'rgba(255,255,255,.12)');
  grd.addColorStop(1, 'rgba(255,255,255,0)');
  g.fillStyle = grd;
  g.fillRect(0, 0, 128, 128);
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}
// ================================================ // СТОЛ И ЛУЧ ЛАМПЫ
// Тёмный дуб: доски вдоль X шириной 92 мм, у каждой свои годовые кольца, длинные поры и светлые чёрточки сердцевинных
// лучей. Всё считается в шейдере в мм, без картинок: при любом приближении чётко. Свет лампы - тот же конус,
// что у SpotLight, плюс блик на лаке. Вне конуса стол почти чёрный и сливается с цветом --stage в CSS
const NOISE = `
float hash(vec2 p) { vec3 q = fract(vec3(p.xyx) * 0.1031); q += dot(q, q.yzx + 33.33); return fract((q.x + q.y) * q.z); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p), u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}`;
// шум в полшага яркости: на тёмных плавных переходах без него видны полосы
const DITHER = 'gl_FragColor.rgb += (hash(gl_FragCoord.xy) - 0.5) / 160.0;';
// Сколько света лампы приходит в точку стола или ковра
const LAMPLIGHT = `
uniform vec3 uLamp, uTint;
uniform vec2 uCone;
float lampAt(vec3 p, out vec3 L) {
  L = uLamp - p;
  float d = length(L), far = length(uLamp);
  L /= d;
  float s = smoothstep(uCone.x, uCone.y, dot(L, uLamp / far));
  return s * s * far * far / (d * d);
}`;
const lampUniforms = () => ({
  uLamp: { value: LAMP.at }, uTint: { value: LAMP.color },
  uCone: { value: new THREE.Vector2(Math.cos(LAMP.angle), Math.cos(LAMP.angle * (1 - LAMP.soft))) },
});
const FLOOR_VERT = 'varying vec3 vP, vN; void main() { vec4 w = modelMatrix * vec4(position, 1.0); vP = w.xyz; vN = normalize(mat3(modelMatrix) * normal); gl_Position = projectionMatrix * viewMatrix * w; }';
// Столешница: ровный верх, сзади скруглённая кромка и торец
function tableGeometry() {
  const side: number[][] = [[1500, 0, 1, 0]], N = 6, { edge, thick, round } = DESK;        // [z, y, нормаль по y, нормаль по z]
  for (let i = 0; i <= N; i++) { const a = i / N * Math.PI / 2; side.push([-edge + round - round * Math.sin(a), -round + round * Math.cos(a), Math.cos(a), -Math.sin(a)]); }
  side.push([-edge, -thick, 0, -1]);
  const pos = [], nor = [], idx = [];
  for (const [z, y, ny, nz] of side) for (const x of [-1500, 1500]) { pos.push(x, y, z); nor.push(0, ny, nz); }
  for (let i = 0; i + 1 < side.length; i++) { const a = i * 2; idx.push(a, a + 1, a + 2, a + 1, a + 3, a + 2); }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('normal', new THREE.Float32BufferAttribute(nor, 3));
  g.setIndex(idx);
  return g;
}
function tableMaterial() {
  return new THREE.ShaderMaterial({
    toneMapped: false,
    uniforms: { ...lampUniforms(), uRug: { value: new THREE.Vector2(RUG.w / 2, RUG.d / 2) }, uTop: { value: -RUG.h - 0.3 } },
    vertexShader: FLOOR_VERT,
    fragmentShader: NOISE + LAMPLIGHT + `
varying vec3 vP, vN;
uniform vec2 uRug;
uniform float uTop;
void main() {
  vec2 p = vec2(vP.x, vP.z - max(0.0, uTop - vP.y));           // рисунок дерева переходит через кромку на торец
  float px = max(length(dFdx(p)), length(dFdy(p)));            // мм на пиксель: мелкое гаснет раньше, чем зарябит
  // доска: номер, место поперёк неё, свой сдвиг рисунка
  float row = floor((p.y + 40.0) / 92.0), across = fract((p.y + 40.0) / 92.0) * 92.0, seed = hash(vec2(row, 7.0));
  vec2 q = vec2(p.x + seed * 900.0, p.y + seed * 340.0);
  // годовые кольца: вытянуты вдоль доски и плавно изгибаются
  float bend = noise(q * vec2(0.0055, 0.02)) * 6.0 + noise(q * vec2(0.016, 0.06)) * 1.2;
  float ring = fract(q.y * 0.1 + bend);
  float late = smoothstep(0.2, 0.85, ring) * (1.0 - smoothstep(0.9, 1.0, ring));
  // волокна, поры (у дуба они длинные и собраны в начале кольца) и сердцевинные лучи
  float f1 = 1.0 - smoothstep(0.25, 0.7, px), f2 = 1.0 - smoothstep(0.12, 0.34, px);
  float fiber = (noise(q * vec2(0.03, 1.4)) - 0.5) * f1 * 0.45 + (noise(q * vec2(0.06, 4.0) + 11.0) - 0.5) * f2 * 0.4;
  float early = 1.0 - smoothstep(0.1, 0.5, ring);
  float pore = smoothstep(0.66 - 0.16 * early, 0.86, noise(q * vec2(0.075, 2.7) + 37.0)) * f2;
  float ray = smoothstep(0.8, 0.93, noise(q * vec2(0.16, 0.55) + 71.0)) * smoothstep(0.4, 0.75, noise(q * vec2(0.012, 0.03) + 3.0)) * f1;
  vec3 wood = mix(vec3(0.118, 0.073, 0.046), vec3(0.047, 0.028, 0.018), late * 0.7);
  wood *= (0.8 + 0.4 * seed) * (0.84 + 0.32 * noise(q * vec2(0.004, 0.03) + 5.0)) * (1.0 + fiber) * (1.0 - 0.62 * pore) * (1.0 + 0.35 * ray);
  float gap = min(across, 92.0 - across);
  wood *= mix(0.12, 1.0, smoothstep(0.1, 0.1 + max(0.5, px), gap)) * mix(0.8, 1.0, smoothstep(0.0, 2.2, gap));
  // у края ковра темнее: он лежит на столе, а не висит
  float edge = length(max(abs(p) - uRug + 1.0, 0.0));
  wood *= mix(0.3, 1.0, smoothstep(0.0, 5.0, edge));
  vec3 L;
  float spot = lampAt(vec3(vP.x, 0.0, vP.z), L);
  vec3 V = normalize(cameraPosition - vP);
  vec3 N0 = normalize(vN), N = normalize(N0 + vec3(0.0, 0.0, fiber * 0.16 + (late - 0.4) * 0.02));
  float shine = pow(max(dot(N, normalize(L + V)), 0.0), 46.0);
  vec3 col = wood * (uTint * spot * max(dot(N0, L), 0.0) * 2.6 + vec3(0.06, 0.065, 0.075) * (1.0 + 2.6 * (1.0 - N0.y) * max(dot(N0, V), 0.0))) + uTint * spot * shine * 0.07 * (1.0 - 0.6 * pore);
  // вдали - цвет комнаты
  col = mix(col, vec3(0.0030, 0.0027, 0.0024), smoothstep(260.0, 900.0, length(p)));
  gl_FragColor = vec4(col, 1.0);
  #include <colorspace_fragment>
  ${DITHER}
}`,
  });
}
// Ковёр: сетка, у которой края скруглены вниз до стола и чуть неровные, как у тканого
function rugGeometry() {
  const R = 1.6, steps = [0, 0.04, 0.14, 0.32, 0.6, 1, 1.6, 4, 8, 13, 19, 26, 34];
  const line = (half: number) => { const a = steps.filter(v => v < half).map(v => v - half); return [...a, 0, ...a.map(v => -v).reverse()]; };
  const xs = line(RUG.w / 2), zs = line(RUG.d / 2), pos = [], nor = [], idx = [];
  const wave = (t: number, k: number) => 0.22 * Math.sin(t * 0.31 + k) + 0.14 * Math.sin(t * 0.83 + k * 2.1);
  const side = (v: number, half: number) => Math.max(0, 1 - (half - Math.abs(v)) / R) * Math.sign(v);   // 0 - ровное место, ±1 - самый край
  for (const z of zs) for (const x of xs) {
    const sx = side(x, RUG.w / 2), sz = side(z, RUG.d / 2), s = Math.min(1, Math.hypot(sx, sz));
    pos.push(x + sx * wave(z, 1), -0.25 - RUG.h * (1 - Math.sqrt(1 - s * s)), z + sz * wave(x, 4));
    const up = Math.sqrt(1 - s * s * 0.96);
    nor.push(sx * 0.98, up, sz * 0.98);
  }
  const n = xs.length;
  for (let j = 0; j + 1 < zs.length; j++) for (let i = 0; i + 1 < n; i++) { const a = j * n + i; idx.push(a, a + n, a + 1, a + 1, a + n, a + n + 1); }
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('normal', new THREE.Float32BufferAttribute(nor, 3));
  g.setIndex(idx);
  return g;
}
// Ворс: узор с картинки, поверх - ряды узелков и пятна, где ворс лёг в другую сторону. Без блеска, к краю зрения чуть светлее
function rugMaterial(tex: THREE.Texture) {
  tex.colorSpace = THREE.SRGBColorSpace;
  return new THREE.ShaderMaterial({
    toneMapped: false,
    uniforms: { ...lampUniforms(), map: { value: tex }, uSize: { value: new THREE.Vector2(RUG.w, RUG.d) }, uTurn: { value: RUG.w > RUG.d ? 1 : 0 } },
    vertexShader: FLOOR_VERT,
    fragmentShader: NOISE + LAMPLIGHT + `
varying vec3 vP, vN;
uniform sampler2D map;
uniform vec2 uSize;
uniform float uTurn;
void main() {
  vec2 p = vP.xz;
  float px = max(length(dFdx(p)), length(dFdy(p)));
  float f = 1.0 - smoothstep(0.1, 0.3, px);
  // узелки: ряды поперёк, в каждом - бугорки со сдвигом; узор чуть сбит по рядам, как у настоящего
  vec2 k = p / vec2(0.42, 0.34);
  float line = floor(k.y);
  k.x += 0.5 * mod(line, 2.0) + 0.25 * hash(vec2(line, 3.0));
  vec2 c = fract(k) - 0.5;
  float knot = 1.0 - smoothstep(0.1, 0.55, length(c * vec2(1.0, 1.15)));
  float yarn = hash(floor(k) + 9.0);
  vec2 uv = clamp(p / uSize + 0.5, 0.002, 0.998);
  vec3 col = texture2D(map, uTurn > 0.5 ? vec2(1.0 - uv.y, 1.0 - uv.x) : vec2(uv.x, 1.0 - uv.y)).rgb;
  col *= mix(1.0, 0.62 + 0.5 * knot + 0.22 * (yarn - 0.5), f);
  col *= 0.86 + 0.28 * noise(p * vec2(0.09, 0.055) + 21.0) + 0.1 * (noise(p * 0.5) - 0.5);
  vec3 N = normalize(vN), L, V = normalize(cameraPosition - vP);
  float spot = lampAt(vP, L);
  float lit = max(dot(N, L), 0.0) * 0.85 + 0.15 * max(N.y, 0.0);
  float velvet = pow(1.0 - max(dot(N, V), 0.0), 3.0);
  col *= uTint * spot * lit * (0.66 + 0.5 * velvet) + vec3(0.03, 0.032, 0.036);
  gl_FragColor = vec4(col, 1.0);
  #include <colorspace_fragment>
  ${DITHER}
}`,
  });
}
// Луч: ярче у лампы, к столу тает; края мягкие, вплотную к камере гаснет
function beamMaterial() {
  return new THREE.ShaderMaterial({
    // premultipliedAlpha и нулевая прозрачность на выходе: луч только добавляет свет, а пустота за столом остаётся пустотой
    transparent: true, depthWrite: false, side: THREE.DoubleSide, toneMapped: false, blending: THREE.AdditiveBlending, premultipliedAlpha: true,
    uniforms: { uTint: { value: LAMP.color }, uFade: { value: 1 }, uLong: { value: LAMP.at.length() }, uWide: { value: 2 * LAMP.at.length() * Math.tan(LAMP.angle) } },
    vertexShader: 'varying vec2 vUv; varying float vD; void main() { vUv = uv; vec4 m = modelViewMatrix * vec4(position, 1.0); vD = -m.z; gl_Position = projectionMatrix * m; }',
    fragmentShader: NOISE + `
varying vec2 vUv;
varying float vD;
uniform vec3 uTint;
uniform float uLong, uWide, uFade;
void main() {
  float high = vUv.y * uLong;                                  // мм над столом
  float x = (vUv.x - 0.5) * uWide / mix(62.0, 9.0, vUv.y);     // у лампы луч узкий, к столу расходится
  float core = 0.7 * exp(-x * x * 3.2) + 0.3 * exp(-x * x * 14.0);
  // ниже верха устройства (25 мм) света в воздухе нет: иначе видно, где плоскость луча режет колпачки
  float a = core * smoothstep(26.0, 112.0, high) * smoothstep(30.0, 150.0, vD);
  gl_FragColor = vec4(uTint * a * uFade * 0.8, 0.0);
  ${DITHER}
}`,
  });
}
// Тень у самого дна: корпус 68×49 мм стоит на столе, а не висит. Размытие - через shadowBlur: ctx.filter Safari не умеет
function contactTexture() {
  const c = document.createElement('canvas');
  c.width = 640; c.height = 540;                     // 5 px на мм
  const g = c.getContext('2d')!;
  g.fillStyle = '#000';
  for (const [blur, a] of [[110, 0.5], [34, 0.55], [8, 0.5]]) {
    g.shadowColor = `rgba(0,0,0,${a})`;
    g.shadowBlur = blur;
    g.shadowOffsetX = 2000;                          // сам прямоугольник - за краем холста, видна только его тень
    roundRect(g, 320 - 168 - 2000, 270 - 120, 336, 240, 40);
    g.fill();
  }
  const t = new THREE.CanvasTexture(c);
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}
// Плетёная оплётка провода: пряди наискосок через одну, светлые сверху и тёмные в щелях. Повторяется без шва
function weaveTexture() {
  const S = 64, c = document.createElement('canvas');
  c.width = c.height = S;
  const g = c.getContext('2d')!;
  g.fillStyle = '#c4c4c1';
  g.fillRect(0, 0, S, S);
  g.lineCap = 'round';
  const strand = (x: number, y: number, d: number) => {
    for (const [w, col] of [[15, '#d6d6d3'], [11, '#ebebe9'], [5, '#f8f8f7']] as [number, string][]) {
      g.strokeStyle = col;
      g.lineWidth = w;
      g.beginPath();
      g.moveTo(x - 9, y - 9 * d);
      g.lineTo(x + 9, y + 9 * d);
      g.stroke();
    }
  };
  for (const ox of [-S, 0, S]) for (const oy of [-S, 0, S]) for (const [x, y, d] of [[16, 16, 1], [48, 16, -1], [16, 48, -1], [48, 48, 1]]) strand(x + ox, y + oy, d);
  const t = new THREE.CanvasTexture(c);
  t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.colorSpace = THREE.SRGBColorSpace;
  return t;
}
// Плата ESP32-C3 Super Mini: тёмный текстолит, металлический разъём USB у задней стенки и чип посередине.
// В модели это одна сетка, поэтому цвета - по месту (мм, Z вверх), в шейдере
function boardMaterial() {
  const m = new THREE.MeshStandardMaterial({ color: '#ffffff', roughness: 0.45, metalness: 0.1, transparent: true, emissive: ACCENT, emissiveIntensity: 0 });
  m.onBeforeCompile = sh => {
    sh.vertexShader = sh.vertexShader.replace('#include <common>', '#include <common>\nvarying vec3 vObjPos;')
      .replace('#include <begin_vertex>', '#include <begin_vertex>\nvObjPos = transformed;');
    sh.fragmentShader = sh.fragmentShader.replace('#include <common>', '#include <common>\nvarying vec3 vObjPos;')
      .replace('#include <color_fragment>', `#include <color_fragment>
        vec3 p = vObjPos;
        float usb = step(46.4, p.y) * step(abs(p.x - 58.95), 4.7);
        vec3 board = vec3(0.008, 0.075, 0.06);
        vec2 pin = vec2(abs(p.x - 58.7) - 7.6, mod(p.y - 31.5, 2.54) - 1.27);
        board = mix(board, vec3(0.6, 0.38, 0.1), 1.0 - smoothstep(0.62, 0.8, length(pin)));
        diffuseColor.rgb = mix(board, vec3(0.34, 0.35, 0.36), usb);`);
  };
  return m;
}
