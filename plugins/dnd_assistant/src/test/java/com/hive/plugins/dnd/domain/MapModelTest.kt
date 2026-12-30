package com.hive.plugins.dnd.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class MapModelTest {
    private val alice = MapActor("alice")
    private val gm = MapActor("gm", isGm = true)
    private val hero = MapToken("hero", "Алиса", TokenKind.CHARACTER, "alice", 0.2, 0.2)

    @Test
    fun gmSetsGridAndPlayersCanOnlyMoveOwnCharacters() {
        val initial = MapState(imageAssetId = "map-1")
        val grid = GridCalibration(cellWidth = 0.04, opacity = 0.4f)
        val withGrid = (initial.apply(gm, MapOperation.SetGrid(grid, 0)) as MapEditResult.Applied).state
        assertEquals(1, withGrid.revision)
        assertTrue(initial.apply(alice, MapOperation.SetGrid(grid, 0)) is MapEditResult.Rejected)

        val withTokens = (withGrid.apply(gm, MapOperation.UpsertToken(hero, 1)) as MapEditResult.Applied).state
        val moved = (withTokens.apply(alice, MapOperation.MoveToken("hero", 0.3, 0.4, 2)) as MapEditResult.Applied).state
        assertEquals(3, moved.revision)
        assertEquals(0.3, moved.tokens["hero"]!!.x, 0.0001)
    }

    @Test
    fun otherPlayersMonstersAndGridAreProtectedAndStaleIsRejected() {
        val token = hero.copy(ownerPeerId = "bob")
        val state = MapState(tokens = mapOf(token.id to token), revision = 5)
        assertTrue(state.apply(alice, MapOperation.MoveToken("hero", 0.1, 0.1, 5)) is MapEditResult.Rejected)
        assertTrue(state.apply(gm, MapOperation.MoveToken("hero", 0.1, 0.1, 4)) is MapEditResult.Rejected)
        val accepted = state.apply(gm, MapOperation.MoveToken("hero", 0.1, 0.1, 5)) as MapEditResult.Applied
        assertEquals(6, accepted.state.revision)
        assertTrue(state.apply(alice, MapOperation.MoveToken("hero", Double.NaN, 0.1, 5)) is MapEditResult.Rejected)
    }
}
