package com.hive.plugins.dnd

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.hive.plugins.dnd.domain.CompendiumEntry
import com.hive.plugins.dnd.domain.CompendiumSearch
import org.json.JSONObject

object CompendiumRepository {
    fun load(context: Context): List<CompendiumEntry> = try {
        val raw = context.assets.open("srd_5_2_starter.json").bufferedReader().use { it.readText() }
        val root = JSONObject(raw)
        val array = root.getJSONArray("entries")
        buildList {
            for (i in 0 until array.length()) {
                val item = array.getJSONObject(i)
                add(
                    CompendiumEntry(
                        id = item.getString("id"),
                        title = item.getString("title"),
                        category = item.getString("category"),
                        text = item.getString("text"),
                        source = root.getString("source"),
                        license = root.getString("license"),
                    )
                )
            }
        }
    } catch (_: Exception) {
        emptyList()
    }
}

@Composable
fun CompendiumScreen() {
    val context = LocalContext.current
    val entries = remember { CompendiumRepository.load(context) }
    var query by remember { mutableStateOf("") }
    val results = remember(entries, query) { CompendiumSearch.search(entries, query) }
    Column(
        Modifier.verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Text(stringResource(R.string.compendium_starter_notice), style = MaterialTheme.typography.bodySmall)
        OutlinedTextField(
            value = query,
            onValueChange = { query = it.take(100) },
            label = { Text(stringResource(R.string.compendium_search)) },
            singleLine = true,
            modifier = Modifier,
        )
        Text(stringResource(R.string.compendium_found, results.size))
        for (entry in results) {
            Text(entry.title, style = MaterialTheme.typography.titleMedium)
            Text("${entry.category} · ${entry.source} · ${entry.license}", style = MaterialTheme.typography.labelSmall)
            Text(entry.text, style = MaterialTheme.typography.bodyMedium)
        }
        if (results.isEmpty()) Text(stringResource(R.string.compendium_empty))
    }
}
