package com.hive.plugins.dnd.domain

enum class Ability(val shortName: String) {
    STR("STR"), DEX("DEX"), CON("CON"), INT("INT"), WIS("WIS"), CHA("CHA")
}

fun abilityModifier(score: Int): Int = Math.floorDiv(score - 10, 2)

/** Минимальная карточка; остальные поля SRD добавляются отдельными версиями. */
data class CharacterSheet(
    val name: String = "Adventurer",
    val className: String = "Fighter",
    val level: Int = 1,
    val strength: Int = 10,
    val dexterity: Int = 10,
    val constitution: Int = 10,
    val intelligence: Int = 10,
    val wisdom: Int = 10,
    val charisma: Int = 10,
    val hp: Int = 10,
    val maxHp: Int = 10,
    val tempHp: Int = 0,
) {
    val proficiencyBonus: Int get() = 2 + (level - 1) / 4

    fun score(ability: Ability): Int = when (ability) {
        Ability.STR -> strength
        Ability.DEX -> dexterity
        Ability.CON -> constitution
        Ability.INT -> intelligence
        Ability.WIS -> wisdom
        Ability.CHA -> charisma
    }

    fun modifier(ability: Ability): Int = abilityModifier(score(ability))

    fun withScore(ability: Ability, value: Int): CharacterSheet {
        val bounded = value.coerceIn(1, 30)
        return when (ability) {
            Ability.STR -> copy(strength = bounded)
            Ability.DEX -> copy(dexterity = bounded)
            Ability.CON -> copy(constitution = bounded)
            Ability.INT -> copy(intelligence = bounded)
            Ability.WIS -> copy(wisdom = bounded)
            Ability.CHA -> copy(charisma = bounded)
        }
    }

    fun withLevel(value: Int): CharacterSheet =
        copy(level = value.coerceIn(1, 20))

    fun adjustHp(delta: Int): CharacterSheet =
        copy(hp = (hp + delta).coerceIn(0, maxHp))

    fun adjustTempHp(delta: Int): CharacterSheet =
        copy(tempHp = (tempHp + delta).coerceIn(0, 999))

    fun withMaxHp(value: Int): CharacterSheet {
        val bounded = value.coerceIn(1, 9999)
        return copy(maxHp = bounded, hp = hp.coerceAtMost(bounded))
    }

    companion object {
        fun normalizeMaxHp(current: Int): Int = current.coerceIn(1, 9999)
    }
}

object CharacterGenerator {
    val standardArray: List<Int> = listOf(15, 14, 13, 12, 10, 8)

    /** Стандартный массив: приоритет характеристик зависит от класса. */
    fun generate(classHint: String = "Fighter"): CharacterSheet {
        val priority = when (classHint.lowercase()) {
            "wizard", "волшебник" -> listOf(Ability.INT, Ability.DEX, Ability.CON, Ability.WIS, Ability.CHA, Ability.STR)
            "rogue", "плут", "вор" -> listOf(Ability.DEX, Ability.CON, Ability.WIS, Ability.INT, Ability.CHA, Ability.STR)
            "cleric", "жрец" -> listOf(Ability.WIS, Ability.CON, Ability.STR, Ability.DEX, Ability.CHA, Ability.INT)
            "ranger", "следопыт" -> listOf(Ability.DEX, Ability.WIS, Ability.CON, Ability.STR, Ability.INT, Ability.CHA)
            else -> listOf(Ability.STR, Ability.CON, Ability.DEX, Ability.WIS, Ability.INT, Ability.CHA)
        }
        var sheet = CharacterSheet(className = classHint)
        priority.zip(standardArray).forEach { (ability, value) ->
            sheet = sheet.withScore(ability, value)
        }
        val hp = 10 + sheet.modifier(Ability.CON)
        return sheet.copy(hp = hp, maxHp = hp, tempHp = 0)
    }
}
