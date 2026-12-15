# Визуальная проверка Hub

Здесь запускается тот же Rust GPUI view, что в Hub для Windows. Канал ОС
подменяется примерами статусов и команд. Макет не регистрирует приложения,
не открывает программы и не загружает реальные пакеты.

Из корня репозитория в Linux с Vulkan (подойдёт Mesa lavapipe), Inter и Rust:

```sh
cargo test --locked
cargo check --locked --tests --target x86_64-pc-windows-gnu
CARGO_TARGET_DIR=target/visual cargo run --locked --manifest-path visual-tests/Cargo.toml -- target/frames
```

Команда cross-check требует MinGW с windres; она не проверяет работу HWND
или установщика. PNG из последней команды показывает реальную отрисовку GPUI
при 200%, но не системные скругления DWM. Состояния установок и
версий в этих кадрах только примеры. Установка, удаление, автозапуск,
интеграции и переключение живого окна требуют Windows.
