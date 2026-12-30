package com.hive.plugins.dnd.domain

enum class TokenKind { CHARACTER, MONSTER, MARKER }

/** Нормализованные координаты центра токена: 0..1 относительно изображения. */
data class MapToken(
    val id: String,
    val label: String,
    val kind: TokenKind,
    val ownerPeerId: String? = null,
    val x: Double,
    val y: Double,
    val sizeCells: Double = 1.0,
    val avatarAssetId: String? = null,
)

/** GM задаёт смещение/размер ячейки/прозрачность; масштаб решётки — эти поля. */
data class GridCalibration(
    val originX: Double = 0.0,
    val originY: Double = 0.0,
    val cellWidth: Double = 0.05,
    val cellHeight: Double = 0.05,
    val opacity: Float = 0.35f,
)

data class MapState(
    val imageAssetId: String? = null,
    val revision: Long = 0,
    val grid: GridCalibration? = null,
    val tokens: Map<String, MapToken> = emptyMap(),
)

data class MapActor(val peerId: String, val isGm: Boolean = false)

sealed interface MapOperation {
    val expectedRevision: Long
    data class SetGrid(val grid: GridCalibration?, override val expectedRevision: Long) : MapOperation
    data class UpsertToken(val token: MapToken, override val expectedRevision: Long) : MapOperation
    data class MoveToken(
        val tokenId: String,
        val x: Double,
        val y: Double,
        override val expectedRevision: Long,
    ) : MapOperation
    data class RemoveToken(val tokenId: String, override val expectedRevision: Long) : MapOperation
}

sealed interface MapEditResult {
    data class Applied(val state: MapState) : MapEditResult
    data class Rejected(val reason: String) : MapEditResult
}

private fun validPoint(x: Double, y: Double): Boolean =
    x.isFinite() && y.isFinite() && x in 0.0..1.0 && y in 0.0..1.0

private fun validGrid(grid: GridCalibration): Boolean =
    grid.originX.isFinite() && grid.originY.isFinite() &&
        grid.originX in 0.0..1.0 && grid.originY in 0.0..1.0 &&
        grid.cellWidth.isFinite() && grid.cellHeight.isFinite() &&
        grid.cellWidth in 0.005..1.0 && grid.cellHeight in 0.005..1.0 &&
        grid.opacity in 0.05f..1f

private fun validToken(token: MapToken): Boolean =
    token.id.isNotBlank() && token.id.length <= 128 &&
        token.label.length <= 128 && validPoint(token.x, token.y) &&
        token.sizeCells.isFinite() && token.sizeCells in 0.25..20.0 &&
        (token.kind == TokenKind.MARKER || !token.ownerPeerId.isNullOrBlank())

fun MapState.applyMapOperation(actor: MapActor, operation: MapOperation): MapEditResult {
    if (operation.expectedRevision != revision) {
        return MapEditResult.Rejected("stale_map_revision")
    }
    val next: MapState = when (operation) {
        is MapOperation.SetGrid -> {
            if (!actor.isGm) return MapEditResult.Rejected("gm_required")
            if (operation.grid != null && !validGrid(operation.grid)) {
                return MapEditResult.Rejected("invalid_grid")
            }
            copy(grid = operation.grid)
        }
        is MapOperation.UpsertToken -> {
            val token = operation.token
            if (!validToken(token)) return MapEditResult.Rejected("invalid_token")
            val previous = tokens[token.id]
            if (!actor.isGm) {
                if (previous == null || previous.ownerPeerId != actor.peerId) {
                    return MapEditResult.Rejected("not_token_owner")
                }
                if (token.ownerPeerId != actor.peerId ||
                    token.kind != TokenKind.CHARACTER ||
                    token.avatarAssetId != previous.avatarAssetId
                ) return MapEditResult.Rejected("gm_required")
            }
            copy(tokens = tokens + (token.id to token))
        }
        is MapOperation.MoveToken -> {
            if (!validPoint(operation.x, operation.y)) {
                return MapEditResult.Rejected("invalid_position")
            }
            val previous = tokens[operation.tokenId]
                ?: return MapEditResult.Rejected("token_not_found")
            val allowed = actor.isGm ||
                (previous.kind == TokenKind.CHARACTER && previous.ownerPeerId == actor.peerId)
            if (!allowed) return MapEditResult.Rejected("not_token_owner")
            copy(tokens = tokens + (previous.id to previous.copy(x = operation.x, y = operation.y)))
        }
        is MapOperation.RemoveToken -> {
            val previous = tokens[operation.tokenId]
                ?: return MapEditResult.Rejected("token_not_found")
            if (!actor.isGm && previous.ownerPeerId != actor.peerId) {
                return MapEditResult.Rejected("not_token_owner")
            }
            copy(tokens = tokens - previous.id)
        }
    }
    return MapEditResult.Applied(next.copy(revision = revision + 1))
}
