package com.byteapps.graffito

// Foreign-side secrets. graffito-shell/uniffi.toml maps the shell's Secret,
// SecretList and SecretQrMatrix onto these classes, so every view field that
// holds a secret is one of them and never the generated wire record
// (SecretText, SecretTextList, SecretQrData), whose data-class toString prints
// the contents. Screen code must NOT name the wire records: the androidTest
// SecretRedactionTest fails if app sources do.
//
// Protected: toString() of a value, and of any generated view data class that
// contains one, is "<redacted>". Not protected: the plain String / List
// returned by reveal(), and whatever a screen does with it (a Text, the
// clipboard, a log line).

class RedactedSecret(private val secret: String) {
    fun reveal(): String = secret
    fun isEmpty(): Boolean = secret.isEmpty()
    override fun toString(): String = "<redacted>"
    override fun equals(other: Any?): Boolean = other is RedactedSecret && other.secret == secret
    override fun hashCode(): Int = secret.hashCode()
}

class RedactedSecretList(private val secrets: List<String>) {
    fun reveal(): List<String> = secrets
    val size: Int get() = secrets.size
    override fun toString(): String = "<redacted>"
    override fun equals(other: Any?): Boolean = other is RedactedSecretList && other.secrets == secrets
    override fun hashCode(): Int = secrets.hashCode()
}

/** A QR code that encodes a secret; modules.size == width * width. */
class RedactedSecretQr(val width: UInt, private val dark: List<Boolean>) {
    fun reveal(): List<Boolean> = dark
    fun isEmpty(): Boolean = width == 0u
    override fun toString(): String = "<redacted>"
    override fun equals(other: Any?): Boolean = other is RedactedSecretQr && other.width == width && other.dark == dark
    override fun hashCode(): Int = 31 * width.hashCode() + dark.hashCode()
}
