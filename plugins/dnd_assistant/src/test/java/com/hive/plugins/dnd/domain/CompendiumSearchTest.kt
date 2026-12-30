package com.hive.plugins.dnd.domain

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class CompendiumSearchTest {
    private val entries = listOf(
        CompendiumEntry("adv", "Advantage", "Rules", "Roll two d20 and use the higher.", "SRD 5.2", "CC-BY-4.0"),
        CompendiumEntry("cover", "Cover", "Rules", "An obstacle can grant a bonus to Armor Class and Dexterity saves.", "SRD 5.2", "CC-BY-4.0"),
        CompendiumEntry("sword", "Longsword", "Equipment", "A martial melee weapon.", "SRD 5.2", "CC-BY-4.0"),
    )

    @Test
    fun searchRanksTitleAndRequiresAllWords() {
        val result = CompendiumSearch.search(entries, "advantage")
        assertEquals("Advantage", result.first().title)
        assertTrue(CompendiumSearch.search(entries, "d20 higher").any { it.id == "adv" })
        assertTrue(CompendiumSearch.search(entries, "d20 sword").isEmpty())
        assertEquals(entries.size, CompendiumSearch.search(entries, "  ").size)
    }
}
