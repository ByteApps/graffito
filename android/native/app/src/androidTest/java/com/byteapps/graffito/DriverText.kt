package com.byteapps.graffito

/**
 * Takes the text of the emulator's graphics driver out of the captured lines. It prints to the same stderr
 * (`s_glBindAttribLocation: bind attrib 0 name inPosition`), and Rust writes a line in pieces, so that text can land
 * inside a `cb:` line, before its line break (CI, 2026-12-26).
 */
class DriverText {
    private var held = ""

    /** The lines that are whole once [line] is read, without the driver's text: none, one or two. */
    fun take(line: String): List<String> {
        // The line cut by the driver's text ended there after all when the next one starts by itself.
        val done = if (held.isNotEmpty() && line.startsWith("cb: ")) listOf(held).also { held = "" } else emptyList()
        val s = held + line
        val at = DRIVER.find(s)
        held = if (at == null) "" else s.substring(0, at.range.first)
        return if (at == null) done + s else done
    }

    private companion object { val DRIVER = Regex("""s_gl[A-Z]\w*: """) }
}
