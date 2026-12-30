package com.hive.plugins.dnd

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.hive.plugins.dnd.domain.Ability
import com.hive.plugins.dnd.domain.CharacterGenerator
import com.hive.plugins.dnd.domain.CharacterSheet
import com.hive.plugins.dnd.domain.DiceRoll
import com.hive.plugins.dnd.domain.DiceRoller
import com.hive.plugins.dnd.domain.DieType
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { MaterialTheme { DndAssistantApp() } }
    }
}

@Composable
private fun DndAssistantApp() {
    var tab by remember { mutableStateOf(0) }
    Column(Modifier.padding(16.dp)) {
        Text(stringResource(R.string.connection_offline), style = MaterialTheme.typography.labelMedium)
        Spacer(Modifier.height(8.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Button(onClick = { tab = 0 }) { Text(stringResource(R.string.tab_character)) }
            Button(onClick = { tab = 1 }) { Text(stringResource(R.string.tab_dice)) }
        }
        Spacer(Modifier.height(12.dp))
        if (tab == 0) CharacterScreen() else DiceScreen()
    }
}

@Composable
private fun CharacterScreen() {
    var sheet by remember { mutableStateOf(CharacterGenerator.generate("Fighter")) }
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Button(onClick = { sheet = CharacterGenerator.generate(sheet.className) }) {
            Text(stringResource(R.string.generate))
        }
        OutlinedTextField(
            value = sheet.name,
            onValueChange = { sheet = sheet.copy(name = it.take(80)) },
            label = { Text(stringResource(R.string.name)) },
            modifier = Modifier.fillMaxWidth(),
        )
        StepperRow(stringResource(R.string.level), sheet.level) { sheet = sheet.withLevel(sheet.level + it) }
        StepperRow(stringResource(R.string.hp), "${sheet.hp}/${sheet.maxHp}") { sheet = sheet.adjustHp(it) }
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
        Button(onClick = { onDelta(-1) }) { Text("−") }
        Text(value, fontWeight = FontWeight.Bold)
        Button(onClick = { onDelta(1) }) { Text("+") }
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
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                for (candidate in row) {
                    Button(
                        onClick = { if (!rolling) die = candidate },
                        enabled = !rolling,
                    ) { Text(candidate.label) }
                }
            }
        }
        Text(
            text = if (rolling) stringResource(R.string.rolling) else result?.let {
                "${it.die.label}: ${it.allDice.joinToString(" + ")} = ${it.total}"
            } ?: die.label,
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
        ) { Text(stringResource(R.string.roll)) }
        Text(result?.let { "d${it.die.sides} total: ${it.total}" } ?: "")
    }
}
