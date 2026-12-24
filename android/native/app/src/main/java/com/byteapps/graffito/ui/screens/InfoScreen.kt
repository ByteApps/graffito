package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.Route

private val UrlPattern = Regex("""(?:https?://)?[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]*[A-Za-z]{2,})+(?:/[^\s]*)?""")

/** The body text with every web address made a tappable link in the primary colour. */
@Composable
private fun linkified(body: String): AnnotatedString {
    val style = TextLinkStyles(SpanStyle(color = MaterialTheme.colorScheme.primary, textDecoration = TextDecoration.Underline))
    return buildAnnotatedString {
        var at = 0
        for (m in UrlPattern.findAll(body)) {
            append(body.substring(at, m.range.first))
            val url = m.value.trimEnd('.', ',', ')')
            val href = if (url.startsWith("http")) url else "https://$url"
            withLink(LinkAnnotation.Url(href, style)) { append(url) }
            at = m.range.first + url.length
        }
        append(body.substring(at))
    }
}

/**
 * About & help (shell route `Info`), pushed from Settings. Title and body
 * come from the view. `infoShowSlint` gates the Slint attribution widget of
 * the Slint app; this app links no Slint, so there is nothing to attribute
 * and the flag is deliberately not rendered (see android/native/README.md).
 */
@Composable
fun InfoScreen(info: InfoView, onBack: () -> Unit) {
    ScreenScaffold(Route.INFO, info.infoTitle, onBack) { pad ->
        Text(
            linkified(info.infoBody),
            style = MaterialTheme.typography.bodyLarge,
            modifier = Modifier
                .fillMaxSize()
                .padding(pad)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = screenMargin(), vertical = 12.dp),
        )
    }
}
