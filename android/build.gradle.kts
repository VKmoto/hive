// Корневой build-файл. Плагины применяются в модулях.
plugins {
    id("com.android.application") version "8.7.2" apply false
    id("org.jetbrains.kotlin.android") version "2.0.21" apply false
    id("org.jetbrains.kotlin.plugin.compose") version "2.0.21" apply false
    // Кросс-компиляция Rust-ядра через cargo-ndk (spec §2.2).
    id("org.mozilla.rust-android-gradle.rust-android") version "0.10.0" apply false
}
