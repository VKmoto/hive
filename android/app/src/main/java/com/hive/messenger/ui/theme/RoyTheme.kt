package com.hive.messenger.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

// Палитра «Рой» (docs/DESIGN_RESEARCH.md): спокойные нейтральные поверхности
// в духе Telegram и один синий акцент. Отдельные роли Material 3 для
// входящих/исходящих пузырей, листов и FAB заданы в обеих темах.

private val DarkColorScheme = darkColorScheme(
    primary = Color(0xFF73BDF2),
    onPrimary = Color(0xFF04344F),
    primaryContainer = Color(0xFF1E4A69),
    onPrimaryContainer = Color(0xFFD6EEFF),
    secondary = Color(0xFFB7CCE0),
    onSecondary = Color(0xFF243441),
    secondaryContainer = Color(0xFF263A4B),
    onSecondaryContainer = Color(0xFFD9E8F5),
    tertiary = Color(0xFF72DDF2),
    onTertiary = Color(0xFF003640),
    tertiaryContainer = Color(0xFF164C5B),
    onTertiaryContainer = Color(0xFFB8EBF7),
    background = Color(0xFF0C151E),
    onBackground = Color(0xFFE6EDF3),
    surface = Color(0xFF101C27),
    onSurface = Color(0xFFE6EDF3),
    surfaceVariant = Color(0xFF253644),
    onSurfaceVariant = Color(0xFF9DADBA),
    surfaceContainerLowest = Color(0xFF0C151E),
    surfaceContainerLow = Color(0xFF111E29),
    surfaceContainer = Color(0xFF172633),
    surfaceContainerHigh = Color(0xFF1D2E3C),
    surfaceContainerHighest = Color(0xFF263A49),
    error = Color(0xFFFFB4AB),
    onError = Color(0xFF690005),
    outline = Color(0xFF7B8B99),
    outlineVariant = Color(0xFF2D3D4A),
    inverseSurface = Color(0xFFE6EDF3),
    inverseOnSurface = Color(0xFF172633),
    inversePrimary = Color(0xFF1673B8),
)

private val LightColorScheme = lightColorScheme(
    primary = Color(0xFF1673B8),
    onPrimary = Color(0xFFFFFFFF),
    primaryContainer = Color(0xFFD5ECFF),
    onPrimaryContainer = Color(0xFF053453),
    secondary = Color(0xFF526272),
    onSecondary = Color(0xFFFFFFFF),
    secondaryContainer = Color(0xFFDDE8F3),
    onSecondaryContainer = Color(0xFF1B2833),
    tertiary = Color(0xFF0C7489),
    onTertiary = Color(0xFFFFFFFF),
    tertiaryContainer = Color(0xFFB8EBF7),
    onTertiaryContainer = Color(0xFF003640),
    background = Color(0xFFF4F7FA),
    onBackground = Color(0xFF13212D),
    surface = Color(0xFFFFFFFF),
    onSurface = Color(0xFF12202C),
    surfaceVariant = Color(0xFFE9EFF5),
    onSurfaceVariant = Color(0xFF5D6D7C),
    surfaceContainerLowest = Color(0xFFFFFFFF),
    surfaceContainerLow = Color(0xFFF8FAFC),
    surfaceContainer = Color(0xFFF0F4F8),
    surfaceContainerHigh = Color(0xFFE9EFF5),
    surfaceContainerHighest = Color(0xFFE2E9F0),
    error = Color(0xFFB42318),
    onError = Color(0xFFFFFFFF),
    outline = Color(0xFF8593A0),
    outlineVariant = Color(0xFFDCE5ED),
    inverseSurface = Color(0xFF13212D),
    inverseOnSurface = Color(0xFFF4F7FA),
    inversePrimary = Color(0xFF73BDF2),
)

// Системный Android sans (Roboto), а не веб-шрифты из дизайн-скилла.
private val RoyTypography = Typography(
    headlineSmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 28.sp,
        lineHeight = 34.sp,
    ),
    titleLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.SemiBold,
        fontSize = 22.sp,
        lineHeight = 28.sp,
    ),
    titleMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 16.sp,
        lineHeight = 22.sp,
    ),
    titleSmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Medium,
        fontSize = 15.sp,
        lineHeight = 20.sp,
    ),
    bodyLarge = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 16.sp,
        lineHeight = 23.sp,
    ),
    bodyMedium = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 14.sp,
        lineHeight = 20.sp,
    ),
    bodySmall = TextStyle(
        fontFamily = FontFamily.SansSerif,
        fontWeight = FontWeight.Normal,
        fontSize = 12.sp,
        lineHeight = 16.sp,
    ),
    labelSmall = TextStyle(
        // Метаданные (время, статусы, счётчики) — моноширинный сигнал
        // лёгкого шифропанка; основной текст остаётся системным sans.
        fontFamily = FontFamily.Monospace,
        fontWeight = FontWeight.Medium,
        fontSize = 11.sp,
        lineHeight = 14.sp,
        letterSpacing = 0.15.sp,
    ),
)

/** Яркий cyan только для технических меток поверх тёмной фотографии. */
val RoySignalCyan = Color(0xFF8CEBFF)

// Токены отступов (docs/DESIGN.md, раздел 4): кратность 4dp.
object RoySpacing {
    val xs = 4.dp
    val sm = 8.dp
    val md = 16.dp
    val lg = 24.dp
    val xl = 32.dp
    val xxl = 48.dp
}

// Токены размеров иконок (docs/DESIGN.md, раздел 6).
object RoyIconSize {
    val sm = 24.dp
    val md = 32.dp
    val lg = 48.dp
}

/**
 * Тема «Рой». Светлая/тёмная — по системной настройке (решение
 * пользователя, docs/DESIGN.md, раздел 0).
 */
@Composable
fun RoyTheme(
    darkTheme: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    val colorScheme = if (darkTheme) DarkColorScheme else LightColorScheme

    MaterialTheme(
        colorScheme = colorScheme,
        typography = RoyTypography,
        content = content,
    )
}
