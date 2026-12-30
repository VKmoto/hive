package com.hive.plugins.dnd.domain

/** Запись локального справочника. source/license обязательны для атрибуции. */
data class CompendiumEntry(
    val id: String,
    val title: String,
    val category: String,
    val text: String,
    val source: String,
    val license: String,
)

object CompendiumSearch {
    fun search(entries: List<CompendiumEntry>, query: String, limit: Int = 100): List<CompendiumEntry> {
        val words = query.lowercase().trim().split(Regex("\\s+")).filter { it.isNotEmpty() }
        if (words.isEmpty()) return entries.take(limit)
        return entries.mapNotNull { entry ->
            val title = entry.title.lowercase()
            val body = entry.text.lowercase()
            val category = entry.category.lowercase()
            val haystack = "$title $category $body"
            if (!words.all { haystack.contains(it) }) return@mapNotNull null
            var score = 0
            for (word in words) {
                if (title == word) score += 100
                else if (title.startsWith(word)) score += 50
                else if (title.contains(word)) score += 25
                if (category.contains(word)) score += 10
                if (body.contains(word)) score += 2
            }
            score to entry
        }.sortedWith(compareByDescending<Pair<Int, CompendiumEntry>> { it.first }.thenBy { it.second.title })
            .take(limit.coerceAtLeast(0))
            .map { it.second }
    }
}
