package com.hive.plugins.dnd.domain

import java.util.Random
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class DiceRollerTest {
    @Test
    fun allSupportedDiceStayWithinBounds() {
        val roller = DiceRoller(Random(42))
        for (die in DieType.entries) {
            val result = roller.roll(die, count = 20, modifier = 3)
            assertTrue(result.allDice.all { it in 1..die.sides })
            assertEquals(result.allDice.sum() + 3, result.total)
        }
    }

    @Test
    fun advantageDropsLowestAndModifierIsApplied() {
        val roller = DiceRoller(Random(1))
        val result = roller.roll(DieType.D20, count = 2, modifier = 2, dropLowest = 1)
        assertEquals(2, result.allDice.size)
        assertEquals(result.allDice.max() + 2, result.total)
        assertEquals(1, result.dropped)
    }

    @Test(expected = IllegalArgumentException::class)
    fun invalidDropIsRejected() {
        DiceRoller(Random(1)).roll(DieType.D6, count = 1, dropLowest = 1)
    }
}
