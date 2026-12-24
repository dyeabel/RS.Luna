plugins {
    id("com.android.application") version "9.5.3" apply false
}

// Sestavené soubory můžou jít mimo repozitář.
System.getenv("JARVIS_SESTAVENI")?.let { slozka ->
    allprojects { layout.buildDirectory = file("$slozka/$name") }
}
