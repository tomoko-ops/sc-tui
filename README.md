<div align="center">

# 🎵 sc-tui

**Лёгкий, быстрый терминальный SoundCloud-клиент на Rust с 3D-вращающимися обложками, живым аудиовизуализатором и офлайн-кешем треков.**

[![Rust](https://img.shields.io/badge/Rust-1.86%2B-orange?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Platform](https://img.shields.io/badge/Linux-Arch%20%2F%20Wayland-1793D1?logo=archlinux&logoColor=white)](https://archlinux.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-e69138.svg)](LICENSE)
[![CI](https://github.com/tomoko-ops/sc-tui/actions/workflows/ci.yml/badge.svg)](https://github.com/tomoko-ops/sc-tui/actions/workflows/ci.yml)

<!-- Сделайте свежий скриншот sc-tui и сохраните как assets/preview.png, затем раскомментируйте строку ниже -->
<!-- ![sc-tui preview](assets/preview.png) -->

</div>

---

## ✨ Возможности

- **🧊 3D-вращающаяся обложка Ultra-HD прямо в Alacritty** (без Kitty/Sixel!):
  - Автоматически повышает разрешение обложек SoundCloud до `-original` / `-t500x500`.
  - Программный 3D-рендерер с перспективой, физической толщиной граней, направленным освещением и 2×2 MSAA.
  - Поддержка **Unicode-секстантов (`U+1FB00..U+1FB3B`, `2×3` = 6 субпикселей на ячейку)** с глобально оптимальным 2-цветным подбором на каждую ячейку, а также режимов квадрантов (`2×2`), полублоков (`1×2`) и плоского `ratatui-image` (`ProtocolType::Halfblocks`).
  - Предпросмотр 3D-обложки при навигации по списку треков.
- **🌊 Прозрачный интерфейс**: все виджеты используют `Color::Reset` (сохраняется прозрачность окна Alacritty / Wayland / Niri) с тёплой золотисто-оранжевой палитрой (`#E69138`) и мини-иконками обложек в списке треков.
- **📊 Живой аудиовизуализатор**: анализ спектра PipeWire в реальном времени (`parec` + быстрое преобразование Фурье на чистом Rust) и отображение активного устройства вывода звука в статус-баре.
- **⚡ Работа без API-ключей SoundCloud**:
  - Загрузка ваших лайков, плейлистов и живой поиск через `yt-dlp` (с поддержкой `--cookies-from-browser` для приватных лайков/плейлистов).
  - Быстрая пакетная догрузка полных названий, исполнителей, длительности и обложек для плейлистов и лайков.
  - Воспроизведение аудио через фоновый `mpv` по Unix-сокету (`/tmp/sc-tui-mpv.sock`) с усиленным сетевым буфером.
- **💾 Умный локальный кеш для слабого интернета**:
  - Мгновенный запуск из `~/.cache/sc-tui/` (`likes.json`, `playlists.json`, обложки).
  - Автоматическое сохранение прослушанных треков и предзагрузка следующего трека из очереди в `~/.cache/sc-tui/audio/` с LRU-очисткой по лимиту (`audio_cache_max_mb`, по умолчанию 512 МБ). Повторное прослушивание работает **мгновенно и без интернета**.
- **🖱️ Полное управление с клавиатуры и мыши**: клик по треку, двойной клик для запуска, перемотка кликом по шкале прогресса, прокрутка колесом мыши.

---

## 📦 Зависимости

Обязательные:
- `mpv` — воспроизведение аудио через JSON IPC
- `yt-dlp` — извлечение треков, плейлистов, поиска и аудиопотоков SoundCloud

Опциональные:
- `alacritty` (с 24-bit TrueColor и стандартным `builtin_box_drawing = true`) — оптимальный рендеринг 3D-секстантов
- `pipewire-pulse` (`parec`, `pactl`) — живой аудиовизуализатор спектра и имя аудиоустройства

---

## 🚀 Установка

### Arch Linux / EndeavourOS (нативный пакет `pacman`)

```bash
git clone https://github.com/tomoko-ops/sc-tui.git
cd sc-tui
makepkg -si
```

Устанавливает `/usr/bin/sc-tui` и ярлык `/usr/share/applications/sc-tui.desktop` (`alacritty -e sc-tui`).
Для пересборки и обновления после правок в коде:

```bash
make install
```

### Любой Linux через Cargo

```bash
git clone https://github.com/tomoko-ops/sc-tui.git
cd sc-tui
cargo install --path .
```

---

## ⚙️ Конфигурация

При первом запуске автоматически создаётся файл `~/.config/sc-tui/config.toml`.
Указать ник SoundCloud и браузер для cookies также можно прямо внутри приложения клавишей **`c`**.

```toml
# Ник профиля из URL https://soundcloud.com/<username>/likes
username = "your-soundcloud-slug"

# Браузер для --cookies-from-browser (нужно, если лайки/плейлисты скрыты)
# Поддерживаются: firefox, chromium, brave, vivaldi, edge, opera
cookies_browser = "firefox"

# Начальная громкость mpv (0..100)
default_volume = 75

# Лимит временного аудио-кеша прослушанных треков (~/.cache/sc-tui/audio/) в МБ (0 = без лимита)
audio_cache_max_mb = 512

# Путь к Unix-сокету mpv IPC
mpv_socket = "/tmp/sc-tui-mpv.sock"

# Дополнительные ссылки на публичные плейлисты (опционально)
extra_playlists = []

# Настройки внешнего вида по умолчанию
rotation_speed = 1.0
axis_3d = "Orbit3D"          # Orbit3D | SpinY | TiltXY | Static
quality = "UltraSextant3D"   # UltraSextant3D | Quadrant3D | Halfblock3D | RatatuiImage
visualizer = "Bars"          # Bars | Mirror | Wave | Off
layout = "Reference"         # Reference | Classic
```

---

## ⌨️ Горячие клавиши

| Клавиша | Действие |
|---|---|
| `↑` / `↓` или `j` / `k` | Навигация по списку треков (с 3D-превью обложки) |
| `Enter` | Запустить трек / открыть плейлист или исполнителя |
| `Esc` / `Backspace` | Вернуться назад / сбросить фильтр |
| `Tab` или `1` / `2` / `3` | Переключить вкладку: **Мои лайки** / **Плейлисты** / **Поиск** |
| `F1` / `F2` / `F3` | Подвкладки: **Все треки** / **Исполнители** / **Плейлисты** |
| `Space` | Пауза / Воспроизведение |
| `n` / `p` | Следующий / Предыдущий трек |
| `←` / `→` | Перемотка на ±5 секунд (также клик по шкале прогресса) |
| `+` / `-` | Громкость ±5% |
| `s` / `l` | Переключить **Shuffle** / **Repeat** (`выкл` → `все` → `один`) |
| `v` | Ось 3D-вращения обложки (`3d ось` / `Y-круг` / `наклон` / `статика`) |
| `g` | Режим рендера обложки (`uhd 2×3` / `hd 2×2` / `std 1×2` / `2d`) |
| `e` | Стиль визуализатора (`Столбики` / `Зеркало` / `Волна` / `Выкл`) |
| `w` / `Shift+Tab` | Переключить компоновку (`Референс` / `Классика 65/35`) |
| `/` | Фильтр по текущему списку (во вкладке **Поиск** — поиск в SoundCloud) |
| `o` | Сортировка списка (`порядок` / `артист` / `название` / `длит.`) |
| `d` | Скачать выбранный трек в локальный аудио-кеш (`●`) |
| `r` | Перечитать `config.toml` и обновить треки из SoundCloud |
| `c` | Окно настроек профиля SoundCloud |
| `?` | Справка по горячим клавишам |
| `q` / `Ctrl+C` | Корректный выход с завершением фонового `mpv` |

---

## 🛠️ Архитектура

```text
sc-tui/
├── Cargo.toml               # Зависимости и профиль релиза (LTO + strip)
├── PKGBUILD                 # Локальный пакет Arch Linux (makepkg -si)
├── Makefile                 # Сборка, тесты и обновление пакета одной командой
├── sc-tui.desktop           # Ярлык запуска через alacritty -e sc-tui
└── rs/                      # Исходный код (вынесен из src/ для безопасности makepkg)
    ├── main.rs              # CLI-флаги, инициализация терминала и ratatui-image Picker
    ├── app.rs               # Состояние, очередь, события клавиатуры/мыши и фоновые задачи
    ├── ui.rs                # Прозрачный TUI в стиле референса + классический режим
    ├── render3d.rs          # 3D OBB ray-caster + 2×3 Sextant / 2×2 Quadrant рендерер
    ├── soundcloud.rs        # yt-dlp парсер + пакетная догрузка метаданных SoundCloud
    ├── cache.rs             # Локальный кеш JSON, обложек (-original) и LRU аудио-кеш
    ├── mpv.rs               # Асинхронный контроллер mpv по Unix-сокету (JSON IPC)
    ├── audio_viz.rs         # PipeWire parec + FFT анализатор спектра + детектор устройства
    ├── config.rs            # Загрузка/сохранение ~/.config/sc-tui/config.toml
    └── models.rs            # Модели данных и состояния плеера
```

---

## 📄 Лицензия

[MIT](LICENSE)
