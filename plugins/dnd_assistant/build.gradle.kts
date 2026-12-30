import java.security.KeyStore
import java.security.MessageDigest
import java.security.cert.X509Certificate
import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

val keystoreProperties = Properties().apply {
    val file = rootProject.file("keystore.properties")
    if (file.exists()) file.inputStream().use { load(it) }
}

android {
    namespace = "com.hive.plugins.dnd"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.hive.plugins.dnd"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
    }

    signingConfigs {
        create("royRelease") {
            val path = keystoreProperties.getProperty("storeFile")
            if (path != null) {
                storeFile = file(path)
                storePassword = keystoreProperties.getProperty("storePassword")
                keyAlias = keystoreProperties.getProperty("keyAlias")
                keyPassword = keystoreProperties.getProperty("keyPassword")
            }
        }
    }
    buildTypes {
        release {
            signingConfig = if (rootProject.file("keystore.properties").exists()) {
                signingConfigs.getByName("royRelease")
            } else null
        }
    }

    buildFeatures {
        compose = true
        aidl = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    val composeBom = platform("androidx.compose:compose-bom:2024.11.00")
    implementation(composeBom)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.9.3")
    testImplementation("junit:junit:4.13.2")
}

// Паспорт плагина получает фактический SHA-256 сертификата той подписи,
// которой будет подписан конкретный APK (debug/release). Placeholder в
// исходном шаблоне никогда не попадает в упакованный APK.
afterEvaluate {
    for (variantName in listOf("debug", "release")) {
        val variantCap = variantName.replaceFirstChar { it.uppercaseChar() }
        val signing = android.buildTypes.getByName(variantName).signingConfig
            ?: android.signingConfigs.findByName(variantName)
        val generatedDir = layout.buildDirectory.dir("generated/dndPluginManifest/$variantName")
        val taskName = "generateDnd${variantCap}Manifest"
        val generateTask = tasks.register(taskName) {
            outputs.file(generatedDir.map { it.file("plugin.json") })
            doLast {
                val config = signing
                    ?: throw GradleException("D&D plugin $variantName must be signed to embed its real certificate fingerprint")
                val storeFile = config.storeFile
                    ?: throw GradleException("Missing keystore for D&D plugin $variantName")
                val keyStore = KeyStore.getInstance(storeFile, config.storePassword!!.toCharArray())
                val cert = keyStore.getCertificate(config.keyAlias)
                    as? X509Certificate
                    ?: throw GradleException("Missing signing certificate for D&D plugin $variantName")
                val fingerprint = MessageDigest.getInstance("SHA-256")
                    .digest(cert.encoded)
                    .joinToString("") { (it.toInt() and 0xff).toString(16).padStart(2, '0') }
                val template = layout.projectDirectory.file("plugin.json.template").asFile.readText()
                val output = generatedDir.get().asFile
                output.mkdirs()
                output.resolve("plugin.json").writeText(
                    template.replace("__SIGNING_CERT_SHA256__", fingerprint)
                )
            }
        }
        android.sourceSets.getByName(variantName).assets.srcDir(generatedDir)
        tasks.configureEach {
            if (name == "merge${variantCap}Assets" ||
                name.contains("${variantCap}Lint") ||
                (name.startsWith("lint") && name.endsWith(variantCap))
            ) {
                dependsOn(generateTask)
            }
        }
    }
}
