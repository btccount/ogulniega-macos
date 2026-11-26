# Ogulniega Minecraft — macOS Port (v0.0.15)

Нативный порт лаунчера **Ogulniega Minecraft** (`0.0.15`) для **macOS** (Apple Silicon / Intel), собранный на Tauri v2 + Rust + `portablemc`.

## Возможности
- Оригинальный интерфейс Ogulniega Launcher (EN / PL), с темой Minecraftia и встроенным окном настроек, модов и починки.
- Автоматическая синхронизация списка версий (`1.19.2` – `26.4-snapshot-8`, Sodium / Vulkan / OptiFine) с официального `ogulniega.com` / `ogulniega-distribution`.
- Автоматическая загрузка нативной JRE от Mojang для macOS (`mac-os-arm64` / `mac-os`) и нативных библиотек LWJGL + автоматический флаг `-XstartOnFirstThread`.
- Менеджер встроенных и пользовательских модов (включение/выключение, удаление, чтение иконок из `fabric.mod.json`, встроенный браузер Modrinth с авторазрешением зависимостей).
- Полный раздел **Repair** (переустановка Java / Minecraft / модов, сброс настроек с сохранением `ViaFabricPlus`, очистка кешей, отключение ресурспаков).
- Копирование диагностических логов в буфер обмена macOS (`pbcopy`) и открытие папок модов в Finder.

## Где хранятся файлы
`~/Library/Application Support/.ogulniega/`
- `launcher/launcher.json` — настройки лаунчера и кеш списка версий
- `client/` — общие файлы Minecraft (`versions`, `libraries`, `assets`, `jvm`, `bin`)
- `legacy-profile/` — игровая директория (`mods/<version>/`, `mods/<version>/preinstalled/`, `options.txt`, `logs/`, `crash-reports/`)
- `shared/` — общие пользовательские папки (`saves`, `resourcepacks`, `shaderpacks`, `screenshots`, `replay_recordings`, `flashback/replays`)

## Установка из Releases
1. Скачай `Ogulniega.Minecraft_0.0.15_aarch64.dmg` со страницы **Releases** и перетащи `Ogulniega Minecraft.app` в `/Applications`.
2. Так как сборка подписана локально (ad-hoc), при первом запуске после скачивания из интернета macOS может показать предупреждение Gatekeeper — выполни в терминале:
```bash
xattr -cr "/Applications/Ogulniega Minecraft.app"
```

## Сборка из исходников
```bash
cd src-tauri && cargo build --release
../scripts/bundle_macos.sh
```
Готовые артефакты:
- `dist/Ogulniega Minecraft.app`
- `dist/Ogulniega Minecraft_0.0.15_aarch64.dmg`
