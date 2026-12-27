package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.certainPayer
import com.byteapps.graffito.ui.screens.payerRefusesPlace
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Which places Change leaves out: only those the one payer always refuses, by the shell's own rule. */
class ChangePlacesTest {
    private val places = listOf("spending", "notebook", "wallet:aa", "wallet:bb", "custom")
    private fun left(payer: String?, watchOnly: Boolean = false) = places.filterNot { payerRefusesPlace(payer, it, watchOnly) }

    @Test
    fun onePayerHasItselfAndATypedAddress() {
        for (payer in listOf("spending", "notebook", "wallet:aa", "wallet:bb")) assertEquals(places.filter { it == payer || it == "custom" }, left(payer))
        assertEquals("a watch-only notebook has itself only", listOf("notebook"), left("notebook", watchOnly = true))
        assertEquals("another payer of it keeps the typed address", listOf("wallet:aa", "custom"), left("wallet:aa", watchOnly = true))
    }

    @Test
    fun aPayerThatIsNotCertainKeepsEveryPlace() {
        for (watchOnly in listOf(false, true)) assertEquals(places, left(null, watchOnly))
    }

    private fun payer(payFrom: String, external: Boolean = false, mixed: Boolean = false, spending: Boolean = true, active: List<String> = listOf("aa")) =
        certainPayer(payFrom, external, mixed, spending, active)

    @Test
    fun thePayerIsCertainOnlyWhenTheViewsAgree() {
        assertEquals("notebook", payer("notebook"))
        assertEquals("spending", payer("spending"))
        assertEquals("wallet:aa", payer("wallet:aa", external = true))
        for (payFrom in listOf("notebook", "spending", "wallet:aa")) for (external in listOf(false, true)) assertNull("several pay", payer(payFrom, external, mixed = true))
        assertNull("another wallet is in use", payer("wallet:bb", external = true))
        assertNull("no wallet is in use", payer("wallet:aa", external = true, active = emptyList()))
        assertNull(payer("wallet:aa"))
        assertNull(payer("notebook", external = true))
        assertNull("no spending wallet to send it to", payer("spending", spending = false))
        assertNull(payer(""))
    }

    /** The rule is a copy: changed in the shell alone, a place that can be used could be missing here. */
    @Test
    fun theShellStillHasThisRule() {
        val root = generateSequence(File("").absoluteFile) { it.parentFile }.first { File(it, "graffito-shell/src").isDirectory }
        val compose = File(root, "graffito-shell/src/app/screens/compose.rs").readText()
        val rule = compose.substringAfter("fn change_paid_by(", "").substringBefore("\n}\n").lines().joinToString("\n") { it.trim() }
        val arms = """
            {
            match self.change_choice.as_str() {
            "custom" => {
            let to = self.custom_change()?;
            let watch = self.ident.as_ref().is_some_and(|i| i.is_watch());
            if watch && payer == "notebook" { Err(ChangeRefused::Line(crate::copy::WATCH_CHANGE)) } else { Ok(to) }
            }
            _ if payer == MIX && self.mix_can_pay(&self.change_place()) => Ok(None),
            "" if payer != MIX => Ok(None),
            own if own == payer => Ok(None),
            _ if payer.starts_with("wallet:") || payer.is_empty() => Err(ChangeRefused::Line(crate::copy::EXTERNAL_CHANGE)),
            _ => Err(ChangeRefused::Line(crate::copy::OWN_CHANGE)),
            }
        """.trimIndent()
        assertTrue("change_paid_by is not the rule copied in payerRefusesPlace: $rule", rule.endsWith(arms))
    }
}
