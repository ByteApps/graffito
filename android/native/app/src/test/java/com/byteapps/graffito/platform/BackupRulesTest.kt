package com.byteapps.graffito.platform

import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Test
import org.w3c.dom.Element

/**
 * No file of the app leaves the phone, by the cloud or to a new phone. `allowBackup="false"` alone does not stop the
 * transfer on some makers' phones, a section that is missing allows everything, and there is no wildcard.
 */
class BackupRulesTest {
    private val main = generateSequence(File("").absoluteFile) { it.parentFile }
        .map { File(it, "android/native/app/src/main") }.first { it.isDirectory }

    private fun root(path: String): Element =
        DocumentBuilderFactory.newInstance().apply { isNamespaceAware = true }.newDocumentBuilder().parse(File(main, path)).documentElement

    private fun Element.children(): List<Element> =
        (0 until childNodes.length).mapNotNull { childNodes.item(it) as? Element }

    /** Every domain of the platform's reference (Auto Backup, "XML config syntax"). */
    private val domains = listOf(
        "root", "file", "database", "sharedpref", "external",
        "device_root", "device_file", "device_database", "device_sharedpref",
    )

    @Test fun theManifestForbidsTheBackupAndNamesTheRules() {
        val android = "http://schemas.android.com/apk/res/android"
        val app = root("AndroidManifest.xml").children().single { it.tagName == "application" }
        assertEquals("false", app.getAttributeNS(android, "allowBackup"))
        assertEquals("@xml/data_extraction_rules", app.getAttributeNS(android, "dataExtractionRules"))
    }

    @Test fun bothSectionsExcludeEveryDomainWhole() {
        val rules = root("res/xml/data_extraction_rules.xml")
        assertEquals("data-extraction-rules", rules.tagName)
        assertEquals(listOf("cloud-backup", "device-transfer"), rules.children().map { it.tagName }.sorted())
        for (section in rules.children()) {
            val excluded = section.children().map { Triple(it.tagName, it.getAttribute("domain"), it.getAttribute("path")) }
            assertEquals(section.tagName, domains.map { Triple("exclude", it, ".") }.sortedBy { it.second }, excluded.sortedBy { it.second })
        }
    }

    /** A second file for another version or a build type would stand in for this one unseen. */
    @Test fun thereIsOneSetOfRules() {
        val found = main.parentFile.walkTopDown().filter { it.name == "data_extraction_rules.xml" }.map { it.relativeTo(main.parentFile).path }.toList()
        assertEquals(listOf("main/res/xml/data_extraction_rules.xml"), found)
    }
}
