package com.hive.plugins.dnd

import android.os.Bundle
import android.graphics.BitmapFactory
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.hive.plugins.dnd.domain.Ability
import com.hive.plugins.dnd.domain.CharacterGenerator
import com.hive.plugins.dnd.domain.CharacterSheet
import com.hive.plugins.dnd.domain.DiceRoll
import com.hive.plugins.dnd.domain.DiceRoller
import com.hive.plugins.dnd.domain.DieType
import com.hive.plugins.dnd.bridge.RoyHostClient
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File

class MainActivity : ComponentActivity() {
    private lateinit var hostClient: RoyHostClient
    private val hostStatus = mutableStateOf("disconnected")

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        hostClient = RoyHostClient(applicationContext, "com.hive.plugins.dnd") { status, _ ->
            hostStatus.value = status
        }
        intent.getStringExtra("launch_token")?.let { hostClient.connect(it) }
        setContent {
            MaterialTheme(colorScheme = dndColors) {
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) { DndAssistantApp(hostStatus.value) }
            }
        }
    }

    override fun onDestroy() {
        hostClient.disconnect()
        super.onDestroy()
    }
}

private val dndColors = darkColorScheme(
    primary = Color(0xFFD4A24C),
    onPrimary = Color(0xFF1A1205),
    secondary = Color(0xFF8FB8BC),
    onSecondary = Color(0xFF0D2427),
    background = Color(0xFF0F172A),
    onBackground = Color(0xFFF5EFE3),
    surface = Color(0xFF192134),
    onSurface = Color(0xFFF5EFE3),
    surfaceVariant = Color(0xFF263247),
    onSurfaceVariant = Color(0xFFCFD8E3),
    error = Color(0xFFFFB4AB),
)

@Composable
private fun DndAssistantApp(hostStatus: String) {
    var tab by remember { mutableStateOf(0) }
    Column(
        Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing).padding(16.dp)
    ) {
        Text(
            if (hostStatus == "disconnected") {
                stringResource(R.string.connection_offline)
            } else {
                stringResource(R.string.connection_status, hostStatus)
            },
            style = MaterialTheme.typography.labelMedium,
        )
        Spacer(Modifier.height(8.dp))
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = { tab = 0 }) { Text(stringResource(R.string.tab_character)) }
            Button(onClick = { tab = 1 }) { Text(stringResource(R.string.tab_dice)) }
            Button(onClick = { tab = 2 }) { Text(stringResource(R.string.map_tab)) }
            Button(onClick = { tab = 3 }) { Text(stringResource(R.string.compendium_tab)) }
        }
        Spacer(Modifier.height(12.dp))
        if (tab == 0) CharacterScreen() else if (tab == 1) DiceScreen()
        else if (tab == 2) MapScreen() else CompendiumScreen()
    }
}

@Composable
private fun CharacterScreen() {
    val context = LocalContext.current
    val avatarFile = remember { File(context.filesDir, "dnd_character_avatar.img") }
    var avatar by remember {
        mutableStateOf(BitmapFactory.decodeFile(avatarFile.absolutePath)?.asImageBitmap())
    }
    val avatarPicker = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) {
            try {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    avatarFile.outputStream().use { output -> input.copyTo(output) }
                }
                avatar = BitmapFactory.decodeFile(avatarFile.absolutePath)?.asImageBitmap()
            } catch (_: Exception) {
                // Недоступный файл оставляет прежний аватар.
            }
        }
    }
    // Никакой автогенерации: до явного нажатия «Сгенерировать» — пустая ручная форма.
    var sheet by remember {
        mutableStateOf(
            CharacterLocalStore.load(context)
                ?: CharacterSheet(name = "", className = "", hp = 0, maxHp = 0)
        )
    }
    LaunchedEffect(sheet) { CharacterLocalStore.save(context, sheet) }
    val defaultClass = stringResource(R.string.default_class)
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Button(onClick = {
            val hint = sheet.className.ifBlank { defaultClass }
            sheet = CharacterGenerator.generate(hint).copy(name = sheet.name)
        }) {
            Text(stringResource(R.string.generate))
        }
        avatar?.let {
            Image(bitmap = it, contentDescription = null, modifier = Modifier.size(96.dp))
        }
        Button(onClick = { avatarPicker.launch("image/*") }) {
            Text(stringResource(R.string.character_avatar_choose))
        }
        OutlinedTextField(
            value = sheet.name,
            onValueChange = { sheet = sheet.copy(name = it.take(80)) },
            label = { Text(stringResource(R.string.name)) },
            modifier = Modifier.fillMaxWidth(),
        )
        StepperRow(stringResource(R.string.level), sheet.level.toString()) {
            sheet = sheet.withLevel(sheet.level + it)
        }
        StepperRow(stringResource(R.string.hp), "${sheet.hp}/${sheet.maxHp}") { sheet = sheet.adjustHp(it) }
        StepperRow(stringResource(R.string.max_hp), sheet.maxHp.toString()) {
            sheet = sheet.withMaxHp(sheet.maxHp + it)
        }
        StepperRow(stringResource(R.string.temp_hp), sheet.tempHp.toString()) {
            sheet = sheet.adjustTempHp(it)
        }
        for (ability in Ability.entries) {
            StepperRow(
                "${ability.shortName}  ${sheet.score(ability)}",
                signed(sheet.modifier(ability)),
            ) { sheet = sheet.withScore(ability, sheet.score(ability) + it) }
        }
    }
}

@Composable
private fun StepperRow(label: String, value: String, onDelta: (Int) -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(label, modifier = Modifier.weight(1f))
        Button(onClick = { onDelta(-1) }, modifier = Modifier.heightIn(min = 48.dp)) { Text("−") }
        Text(value, fontWeight = FontWeight.Bold)
        Button(onClick = { onDelta(1) }, modifier = Modifier.heightIn(min = 48.dp)) { Text("+") }
    }
}

private fun signed(value: Int): String = if (value > 0) "+$value" else value.toString()

@Composable
private fun DiceScreen() {
    val roller = remember { DiceRoller() }
    val scope = rememberCoroutineScope()
    var die by remember { mutableStateOf(DieType.D20) }
    var result by remember { mutableStateOf<DiceRoll?>(null) }
    var rolling by remember { mutableStateOf(false) }
    var turns by remember { mutableIntStateOf(0) }
    val angle by animateFloatAsState(
        targetValue = turns * 360f,
        animationSpec = tween(durationMillis = if (rolling) 650 else 0),
        label = "diceRotation",
    )
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        for (row in DieType.entries.chunked(5)) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (candidate in row) {
                    Button(
                        onClick = { if (!rolling) die = candidate },
                        enabled = !rolling,
                        modifier = Modifier.heightIn(min = 48.dp),
                    ) { Text(candidate.label) }
                }
            }
        }
        Text(
            text = if (rolling) {
                stringResource(R.string.rolling)
            } else {
                result?.let {
                    stringResource(
                        R.string.dice_result,
                        it.die.label,
                        it.allDice.joinToString(" + "),
                        it.total,
                    )
                } ?: die.label
            },
            style = MaterialTheme.typography.headlineMedium,
            fontWeight = FontWeight.Bold,
            modifier = Modifier.rotate(if (rolling) angle % 360f else 0f),
        )
        Button(
            onClick = {
                if (!rolling) {
                    rolling = true
                    turns += 1
                    scope.launch {
                        delay(650)
                        result = roller.roll(die)
                        rolling = false
                    }
                }
            },
            enabled = !rolling,
            modifier = Modifier.heightIn(min = 48.dp),
        ) { Text(stringResource(R.string.roll)) }
        Text(
            result?.let {
                stringResource(R.string.dice_total, it.die.label, it.total)
            } ?: ""
        )
    }
}
