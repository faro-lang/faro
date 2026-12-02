import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import org.jetbrains.kotlin.gradle.tasks.KotlinCompile

plugins {
    id("java")
    id("org.jetbrains.kotlin.jvm") version "2.4.21"
    id("org.jetbrains.intellij.platform") version "2.20.1"
}

group = providers.gradleProperty("pluginGroup").get()
version = providers.gradleProperty("pluginVersion").get()

repositories {
    mavenCentral()
    intellijPlatform {
        defaultRepositories()
    }
}

val localRiderPath = providers.gradleProperty("riderLocalPath").orNull
    ?: listOf(
        "/Applications/Rider.app/Contents",
        "/Applications/Rider.app",
    ).firstOrNull { file(it).exists() }

dependencies {
    intellijPlatform {
        if (localRiderPath != null) {
            local(localRiderPath)
        } else {
            rider(providers.gradleProperty("platformVersion"))
        }
        bundledPlugin("org.jetbrains.plugins.textmate")
    }
    testImplementation("junit:junit:4.13.2")
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

val generatedTextMateRoot = layout.buildDirectory.dir("generated-textmate")
val generatedTextMateDir = generatedTextMateRoot.map { it.dir("textmate/faro") }
val sharedGrammarsDir = layout.projectDirectory.dir("../grammars")

val syncFaroGrammar by tasks.registering(Sync::class) {
    from(layout.projectDirectory.file("src/main/textmate/faro/package.json"))
    from(sharedGrammarsDir.file("language-configuration.json"))
    from(sharedGrammarsDir.file("faro.tmLanguage.json")) {
        into("syntaxes")
    }
    into(generatedTextMateDir)
}

sourceSets {
    main {
        resources {
            srcDir(generatedTextMateRoot)
        }
    }
}

intellijPlatform {
    buildSearchableOptions = false
    pluginConfiguration {
        id = "dev.farolang.jetbrains"
        name = "Faro"
        version = providers.gradleProperty("pluginVersion")
        ideaVersion {
            sinceBuild = providers.gradleProperty("pluginSinceBuild")
            untilBuild = provider { null }
        }
    }
}

tasks {
    withType<KotlinCompile>().configureEach {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_21)
        }
    }

    processResources {
        dependsOn(syncFaroGrammar)
    }

    prepareSandbox {
        dependsOn(syncFaroGrammar)
        from(generatedTextMateDir) {
            into("${intellijPlatform.projectName.get()}/textmate/faro")
        }
    }

    test {
        dependsOn(syncFaroGrammar)
        systemProperty(
            "faro.generated.textmate.dir",
            generatedTextMateDir.get().asFile.absolutePath,
        )
        systemProperty(
            "faro.canonical.grammar.path",
            sharedGrammarsDir.file("faro.tmLanguage.json").asFile.absolutePath,
        )
    }
}
