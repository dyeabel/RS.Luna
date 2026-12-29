plugins {
    id("com.android.application")
}

android {
    namespace = "io.github.dyeabel.jarvis"
    compileSdk = 37
    buildToolsVersion = "36.0.0"

    defaultConfig {
        // Po prvním nahrání do Google Play už jméno změnit nejde.
        applicationId = "io.github.dyeabel.jarvis"
        minSdk = 30
        // Od verze 37 potřebuje domácí síť zvláštní povolení ACCESS_LOCAL_NETWORK.
        targetSdk = 36
        // Google Play chce u každého nahrání vyšší číslo.
        versionCode = (System.getenv("LUNA_VERZE") ?: "1").toInt()
        versionName = "1.0.$versionCode"
    }
    buildFeatures {
        buildConfig = true
    }
    buildTypes {
        // Zkouška v emulátoru umí spárovat jen ladicí verzi, takhle projde i zmenšený kód.
        debug {
            isMinifyEnabled = System.getenv("LUNA_ZMENSIT") != null
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "pravidla.pro")
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "pravidla.pro")
        }
    }
    // Jazyk se přepíná i v aplikaci, obchod proto musí dodat všechny, ne jen ten z telefonu.
    bundle {
        language { enableSplit = false }
    }
    lint {
        warningsAsErrors = true
        // Texty natvrdo v kódu hlídá JazykTest (zadnyTextNezustalVKodu). Verze knihoven hlídá člověk.
        // MissingQuantity chce česky i tvar pro desetinná čísla, ta aplikace neskloňuje.
        disable += setOf("SetTextI18n", "MissingQuantity", "UseKtx", "GradleDependency", "AndroidGradlePluginVersion", "OldTargetApi", "NewerVersionAvailable")
    }
}

dependencies {
    // Čtečka QR kódů ze služeb Google Play. Aplikace díky ní nepotřebuje povolení ke kameře.
    implementation("com.google.android.gms:play-services-code-scanner:16.1.0")
    testImplementation("junit:junit:4.13.2")
}
