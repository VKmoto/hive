package com.hive.plugins.dnd

import android.content.Context
import com.hive.plugins.dnd.domain.GridCalibration
import com.hive.plugins.dnd.domain.MapState
import com.hive.plugins.dnd.domain.MapToken
import com.hive.plugins.dnd.domain.TokenKind
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/** Локальное состояние карты в приватной директории плагина. */
object MapLocalStore {
    private const val FILE = "dnd_map_state.json"

    fun save(context: Context, state: MapState): Boolean = try {
        val root = JSONObject()
            .put("version", 1)
            .put("imageAssetId", state.imageAssetId ?: JSONObject.NULL)
            .put("revision", state.revision)
            .put("grid", state.grid?.let {
                JSONObject()
                    .put("originX", it.originX)
                    .put("originY", it.originY)
                    .put("cellWidth", it.cellWidth)
                    .put("cellHeight", it.cellHeight)
                    .put("opacity", it.opacity.toDouble())
            } ?: JSONObject.NULL)
        val tokens = JSONArray()
        for (token in state.tokens.values) {
            tokens.put(
                JSONObject()
                    .put("id", token.id)
                    .put("label", token.label)
                    .put("kind", token.kind.name)
                    .put("ownerPeerId", token.ownerPeerId ?: JSONObject.NULL)
                    .put("x", token.x)
                    .put("y", token.y)
                    .put("sizeCells", token.sizeCells)
                    .put("avatarAssetId", token.avatarAssetId ?: JSONObject.NULL)
            )
        }
        root.put("tokens", tokens)
        File(context.filesDir, FILE).writeText(root.toString())
        true
    } catch (_: Exception) {
        false
    }

    fun load(context: Context): MapState? {
        return try {
        val file = File(context.filesDir, FILE)
        if (!file.exists()) return null
        val root = JSONObject(file.readText())
        if (root.getInt("version") != 1) return null
        val image = if (root.isNull("imageAssetId")) null else root.getString("imageAssetId")
        val grid = if (root.isNull("grid")) null else root.getJSONObject("grid").let {
            GridCalibration(
                it.getDouble("originX"),
                it.getDouble("originY"),
                it.getDouble("cellWidth"),
                it.getDouble("cellHeight"),
                it.getDouble("opacity").toFloat(),
            )
        }
        val tokens = LinkedHashMap<String, MapToken>()
        val array = root.getJSONArray("tokens")
        for (i in 0 until array.length()) {
            val item = array.getJSONObject(i)
            val token = MapToken(
                id = item.getString("id"),
                label = item.getString("label"),
                kind = TokenKind.valueOf(item.getString("kind")),
                ownerPeerId = if (item.isNull("ownerPeerId")) null else item.getString("ownerPeerId"),
                x = item.getDouble("x"),
                y = item.getDouble("y"),
                sizeCells = item.getDouble("sizeCells"),
                avatarAssetId = if (item.isNull("avatarAssetId")) null else item.getString("avatarAssetId"),
            )
            tokens[token.id] = token
        }
        MapState(image, root.getLong("revision"), grid, tokens)
        } catch (_: Exception) {
            null
        }
    }
}
