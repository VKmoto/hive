package com.hive.plugins.dnd.domain

import java.security.SecureRandom
import java.util.Random

enum class DieType(val sides: Int) {
    D2(2), D3(3), D4(4), D6(6), D8(8), D10(10), D12(12), D20(20), D100(100);
    val label: String get() = "d$sides"
}

data class DiceRoll(
    val die: DieType,
    val allDice: List<Int>,
    val dropped: Int,
    val modifier: Int,
    val total: Int,
)

class DiceRoller(private val random: Random = SecureRandom()) {
    fun roll(
        die: DieType,
        count: Int = 1,
        modifier: Int = 0,
        dropLowest: Int = 0,
    ): DiceRoll {
        require(count in 1..100) { "count must be 1..100" }
        require(dropLowest in 0 until count) { "dropLowest must be less than count" }
        require(modifier in -1000..1000) { "modifier out of range" }
        val rolls = List(count) { random.nextInt(die.sides) + 1 }
        val kept = rolls.sorted().drop(dropLowest)
        return DiceRoll(die, rolls, dropLowest, modifier, kept.sum() + modifier)
    }
}
