package com.hive.messenger.ui.components

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.painterResource
import com.hive.messenger.R

/** Единые приглушённые обои для всех экранов Roy, кроме приветственного. */
@Composable
fun RoyWallpaper(modifier: Modifier = Modifier) {
    val dark = isSystemInDarkTheme()
    Box(modifier = modifier.fillMaxSize()) {
        Image(
            painter = painterResource(R.drawable.welcome_city),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            modifier = Modifier.fillMaxSize(),
        )
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(if (dark) Color(0xD90D1823) else Color(0xB8D4E3EE)),
        )
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(
                    Brush.verticalGradient(
                        listOf(
                            Color.Transparent,
                            if (dark) Color(0x66050B12) else Color(0x330C2B42),
                        )
                    )
                ),
        )
    }
}
