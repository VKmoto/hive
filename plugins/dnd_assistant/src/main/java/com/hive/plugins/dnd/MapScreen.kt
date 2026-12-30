package com.hive.plugins.dnd

import android.graphics.BitmapFactory
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import com.hive.plugins.dnd.domain.GridCalibration
import com.hive.plugins.dnd.domain.MapActor
import com.hive.plugins.dnd.domain.MapEditResult
import com.hive.plugins.dnd.domain.MapOperation
import com.hive.plugins.dnd.domain.MapOperation.MoveToken
import com.hive.plugins.dnd.domain.MapOperation.UpsertToken
import com.hive.plugins.dnd.domain.MapState
import com.hive.plugins.dnd.domain.MapToken
import com.hive.plugins.dnd.domain.TokenKind
import com.hive.plugins.dnd.domain.applyMapOperation
import java.io.File
import kotlin.math.min

private val MapGold = Color(0xFFD4A24C)
private val MapTeal = Color(0xFF8FB8BC)
private val MapCoral = Color(0xFFE07A5F)

@Composable
fun MapScreen() {
    val context = LocalContext.current
    var state by remember { mutableStateOf(MapLocalStore.load(context) ?: MapState()) }
    var image by remember {
        mutableStateOf<ImageBitmap?>(
            state.imageAssetId?.let { id ->
                BitmapFactory.decodeFile(File(context.filesDir, id).absolutePath)?.asImageBitmap()
            }
        )
    }
    var gmMode by remember { mutableStateOf(true) }
    var nextToken by remember {
        mutableStateOf(
            (state.tokens.keys.mapNotNull { it.removePrefix("local-").toIntOrNull() }.maxOrNull() ?: 0) + 1
        )
    }
    var zoom by remember { mutableFloatStateOf(1f) }
    var pan by remember { mutableStateOf(Offset.Zero) }
    var avatarTarget by remember { mutableStateOf<String?>(null) }
    val tokenRadius = with(LocalDensity.current) { 10.dp.toPx() }
    LaunchedEffect(state) { MapLocalStore.save(context, state) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) {
            try {
                val file = File(context.filesDir, "dnd_map_${System.currentTimeMillis()}.img")
                context.contentResolver.openInputStream(uri)?.use { input ->
                    file.outputStream().use { output -> input.copyTo(output) }
                }
                val decoded = BitmapFactory.decodeFile(file.absolutePath)
                if (decoded != null) {
                    image = decoded.asImageBitmap()
                    state = state.copy(imageAssetId = file.name, revision = state.revision + 1)
                }
            } catch (_: Exception) {
                // Неподходящий/недоступный файл: текущая карта остаётся.
            }
        }
    }
    val avatarPicker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        val targetId = avatarTarget
        if (uri != null && targetId != null) {
            try {
                val file = File(context.filesDir, "dnd_avatar_${System.currentTimeMillis()}.img")
                context.contentResolver.openInputStream(uri)?.use { input ->
                    file.outputStream().use { output -> input.copyTo(output) }
                }
                val target = state.tokens[targetId]
                if (target != null) {
                    val result = state.applyMapOperation(
                        MapActor("local", isGm = gmMode),
                        UpsertToken(target.copy(avatarAssetId = file.name), state.revision),
                    )
                    if (result is MapEditResult.Applied) state = result.state
                }
            } catch (_: Exception) {
                // Файл недоступен: оставляем прежний аватар/кружок.
            }
        }
        avatarTarget = null
    }
    val avatarBitmaps = remember(state.tokens) {
        state.tokens.values.mapNotNull { token ->
            val asset = token.avatarAssetId ?: return@mapNotNull null
            val bitmap = BitmapFactory.decodeFile(File(context.filesDir, asset).absolutePath)
                ?.asImageBitmap() ?: return@mapNotNull null
            token.id to bitmap
        }.toMap()
    }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(onClick = { picker.launch("image/*") }) { Text(stringResource(R.string.map_load_photo)) }
        Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
            Text("GM", modifier = Modifier.weight(1f))
            Switch(checked = gmMode, onCheckedChange = { gmMode = it })
        }
        val drawn = image
        if (drawn != null) {
            Canvas(
                Modifier
                    .fillMaxWidth()
                    .aspectRatio(1f)
                    .clipToBounds()
                    .pointerInput(Unit) {
                        detectTransformGestures { _, panChange, zoomChange, _ ->
                            val nextZoom = (zoom * zoomChange).coerceIn(1f, 6f)
                            val nextPan = pan + panChange
                            val maxX = (nextZoom - 1f) * size.width / 2f
                            val maxY = (nextZoom - 1f) * size.height / 2f
                            pan = Offset(
                                nextPan.x.coerceIn(-maxX, maxX),
                                nextPan.y.coerceIn(-maxY, maxY),
                            )
                            zoom = nextZoom
                        }
                    }
                    .graphicsLayer {
                        scaleX = zoom
                        scaleY = zoom
                        translationX = pan.x
                        translationY = pan.y
                    }
            ) {
                val square = min(size.width, size.height)
                val dx = (size.width - square) / 2f
                val dy = (size.height - square) / 2f
                drawImage(
                    image = drawn,
                    dstOffset = IntOffset(dx.toInt(), dy.toInt()),
                    dstSize = IntSize(square.toInt(), square.toInt()),
                )
                val grid = state.grid
                if (grid != null) {
                    val startX = dx + grid.originX.toFloat() * square
                    var x = startX
                    while (x <= dx + square) {
                        drawLine(
                            color = MapGold,
                            start = Offset(x, dy),
                            end = Offset(x, dy + square),
                            strokeWidth = 1.5f,
                            alpha = grid.opacity,
                        )
                        x += grid.cellWidth.toFloat() * square
                    }
                    val startY = dy + grid.originY.toFloat() * square
                    var y = startY
                    while (y <= dy + square) {
                        drawLine(
                            color = MapGold,
                            start = Offset(dx, y),
                            end = Offset(dx + square, y),
                            strokeWidth = 1.5f,
                            alpha = grid.opacity,
                        )
                        y += grid.cellHeight.toFloat() * square
                    }
                }
                for (token in state.tokens.values) {
                    val color = when (token.kind) {
                        TokenKind.CHARACTER -> MapTeal
                        TokenKind.MONSTER -> MapCoral
                        TokenKind.MARKER -> MapGold
                    }
                    val centerX = dx + token.x.toFloat() * square
                    val centerY = dy + token.y.toFloat() * square
                    val avatar = avatarBitmaps[token.id]
                    if (avatar != null) {
                        val radius = tokenRadius * 2f
                        drawImage(
                            image = avatar,
                            dstOffset = IntOffset((centerX - radius).toInt(), (centerY - radius).toInt()),
                            dstSize = IntSize((radius * 2).toInt(), (radius * 2).toInt()),
                        )
                    } else {
                        drawCircle(
                            color = color,
                            radius = tokenRadius,
                            center = Offset(centerX, centerY),
                        )
                    }
                }
            }
        } else {
            Text(stringResource(R.string.map_not_loaded))
        }
        if (drawn != null) {
            Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically) {
                Button(
                    onClick = {
                        zoom = (zoom - 0.5f).coerceAtLeast(1f)
                        if (zoom == 1f) pan = Offset.Zero
                    },
                    enabled = zoom > 1f,
                ) { Text("−") }
                Text(
                    text = "${"%.1f".format(zoom)}×",
                    modifier = Modifier.padding(horizontal = 8.dp),
                )
                Button(
                    onClick = { zoom = (zoom + 0.5f).coerceAtMost(6f) },
                    enabled = zoom < 6f,
                ) { Text("+") }
                Button(onClick = {
                    zoom = 1f
                    pan = Offset.Zero
                }) { Text(stringResource(R.string.map_reset_zoom)) }
            }
        }
        val grid = state.grid
        if (gmMode) {
            if (grid == null) {
                Button(onClick = {
                    state = state.copy(grid = GridCalibration(), revision = state.revision + 1)
                }) { Text(stringResource(R.string.map_enable_grid)) }
            } else {
                Text(stringResource(R.string.map_cell_size, "%.3f".format(grid.cellWidth)))
                Slider(
                    value = grid.cellWidth.toFloat(),
                    onValueChange = {
                        val v = it.coerceIn(0.02f, 0.25f).toDouble()
                        state = state.copy(
                            grid = grid.copy(cellWidth = v, cellHeight = v),
                            revision = state.revision + 1,
                        )
                    },
                    valueRange = 0.02f..0.25f,
                    enabled = image != null,
                )
                Text(stringResource(R.string.map_opacity, "%.2f".format(grid.opacity)))
                Slider(
                    value = grid.opacity,
                    onValueChange = {
                        state = state.copy(
                            grid = grid.copy(opacity = it.coerceIn(0.05f, 0.9f)),
                            revision = state.revision + 1,
                        )
                    },
                    valueRange = 0.05f..0.9f,
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((label, kind) in listOf(
                    stringResource(R.string.map_marker) to TokenKind.MARKER,
                    stringResource(R.string.map_hero) to TokenKind.CHARACTER,
                    stringResource(R.string.map_monster) to TokenKind.MONSTER,
                )) {
                    Button(onClick = {
                        val id = "local-${nextToken++}"
                        val token = MapToken(
                            id = id,
                            label = "$label $nextToken",
                            kind = kind,
                            ownerPeerId = if (kind == TokenKind.CHARACTER) "local" else null,
                            x = 0.5,
                            y = 0.5,
                        )
                        val result = state.applyMapOperation(
                            MapActor("local", isGm = gmMode),
                            MapOperation.UpsertToken(token, state.revision),
                        )
                        if (result is MapEditResult.Applied) state = result.state
                    }) { Text(label) }
                }
            }
        }
        Text(stringResource(R.string.map_token_footer, state.tokens.size))
        val moveToken: (MapToken, Double, Double) -> Unit = { token, dx, dy ->
            val result = state.applyMapOperation(
                MapActor("local", isGm = gmMode),
                MoveToken(
                    token.id,
                    (token.x + dx).coerceIn(0.0, 1.0),
                    (token.y + dy).coerceIn(0.0, 1.0),
                    state.revision,
                ),
            )
            if (result is MapEditResult.Applied) state = result.state
        }
        for (token in state.tokens.values) {
            val canMove = gmMode ||
                (token.kind == TokenKind.CHARACTER && token.ownerPeerId == "local")
            if (canMove) {
                Text("${token.label}: ${"%.2f".format(token.x)}, ${"%.2f".format(token.y)}")
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Button(onClick = { moveToken(token, 0.0, -0.025) }) { Text("↑") }
                    Button(onClick = { moveToken(token, 0.0, 0.025) }) { Text("↓") }
                    Button(onClick = { moveToken(token, -0.025, 0.0) }) { Text("←") }
                    Button(onClick = { moveToken(token, 0.025, 0.0) }) { Text("→") }
                }
                if (gmMode) {
                    Button(onClick = {
                        avatarTarget = token.id
                        avatarPicker.launch("image/*")
                    }) { Text(stringResource(R.string.map_avatar_photo)) }
                }
            }
        }
    }
}
