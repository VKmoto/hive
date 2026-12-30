package com.hive.plugins.dnd.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CharacterSheetTest {
    @Test
    fun standardArrayGenerationUsesAllScoresOnceAndClassHint() {
        val fighter = CharacterGenerator.generate("Fighter")
        val wizard = CharacterGenerator.generate("Wizard")
        assertEquals(15, fighter.strength)
        assertEquals(15, wizard.intelligence)
        assertEquals(CharacterGenerator.standardArray.toSet(), Ability.entries.map { fighter.score(it) }.toSet())
        assertTrue(fighter.hp in 1..fighter.maxHp)
    }

    @Test
    fun modifiersAndMutableHpAreBounded() {
        assertEquals(-1, abilityModifier(8))
        assertEquals(0, abilityModifier(10))
        assertEquals(5, abilityModifier(20))
        val sheet = CharacterSheet(hp = 5, maxHp = 5, level = 5)
        assertEquals(5, sheet.adjustHp(10).hp)
        assertEquals(0, sheet.adjustHp(-10).hp)
        assertEquals(0, sheet.adjustTempHp(-1).tempHp)
        assertEquals(3, sheet.adjustTempHp(3).tempHp)
        assertEquals(20, sheet.withLevel(99).level)
        assertEquals(1, sheet.withLevel(-2).level)
        assertEquals(3, sheet.withMaxHp(3).hp)
        assertEquals(3, sheet.withMaxHp(3).maxHp)
        assertEquals(1, sheet.withMaxHp(0).maxHp)
    }
}
