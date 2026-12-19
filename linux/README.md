# Gradient Native — Linux (GTK4 + Libadwaita)

Нативна оболонка для Linux на базі **Rust**, **GTK4** та **Libadwaita**, яка працює поверх спільного ядра `gradient-core` через NDJSON-протокол v2.

## Особливості Linux-клієнта
- Нативний інтерфейс у стилі macOS / сучасного Linux (`AdwNavigationSplitView`, `AdwViewSwitcher`, картки профілів, підтримка світлої/темної/системної теми).
- **Microsoft OAuth через системний браузер** (`gtk4::UriLauncher`) без `WebKitGTK` — уникає проблем на NVIDIA + Wayland.
- Повна підтримка бібліотеки профілів, швидкого переходу, каталогу Modrinth / CurseForge, черги завантажень, контенту (`.jar` / `.zip`), світів, серверів (з живим пінгом), живих логів (з аналізом збоїв і завантаженням на `mclo.gs`), акаунтів і налаштувань Java / пам’яті.

## Системні вимоги

AppImage і архів `.tar.gz` використовують системні GTK і Libadwaita, тому потрібні **GTK 4.12+**, **Libadwaita 1.4+** (`AdwNavigationSplitView`) і **glibc 2.39+**. Це Ubuntu 24.04+, Linux Mint 22+, Debian 13+, Fedora 40+ та актуальний Arch. Ubuntu 22.04 / Debian 12 не підтримуються: у них Libadwaita 1.1 / 1.2.

## Залежності для збірки

### Ubuntu / Debian (24.04+)
```bash
sudo apt-get update
sudo apt-get install -y libgtk-4-dev libadwaita-1-dev pkg-config build-essential
```

### Fedora
```bash
sudo dnf install gtk4-devel libadwaita-devel pkgconf-pkg-config gcc
```

### Arch Linux
```bash
sudo pacman -S gtk4 libadwaita pkgconf base-devel
```

## Збірка та запуск

1. Зберіть спільне Rust-ядро `gradient-core`:
```bash
cd ../core
SQLX_OFFLINE=true cargo build --locked --release -p gradient-core
```

2. Зберіть і запустіть Linux-клієнт:
```bash
cd ../linux
GRADIENT_CORE="../core/target/release/gradient-core" cargo run --release
```

Якщо бінарники `gradient-linux` та `gradient-core` лежать поруч в одному каталозі, змінна `GRADIENT_CORE` не потрібна.

## Запуск AppImage та автооновлення

У GitHub Releases публікується `gradient-native-linux-x86_64.AppImage` разом із `gradient-native-linux-x86_64.AppImage.sha256`:

```bash
chmod +x gradient-native-linux-x86_64.AppImage
./gradient-native-linux-x86_64.AppImage
```

При запуску з **AppImage** лаунчер автоматично перевіряє нові релізи `native-v*` на GitHub, показує одноразовий діалог / банер і кнопку **Оновити Gradient** у бічній панелі, перевіряє заголовок ELF і контрольну суму SHA-256, атомарно замінює файл `$APPIMAGE` та перезапускається.

