// Native (Jetpack Compose) Graffito app over the UniFFI bridge. Separate from
// ../play, which packages the Slint build.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "graffito-native"
include(":app")
