// No fixture files are written. The real D6 has two pickup tracks in P0184.
if (p.hasInit()) {
    auto d6 = p.whiteBank()
                  .getParentDirectory()
                  .getSiblingFile("Clavinet")
                  .getChildFile("P0184 - Hohner Clavinet D6 S 6.1.npno");
    if (d6.existsAsFile()) {
        MemoryBlock original, saved;
        p.getStateInformation(original);
        ui.syncEditor();
        ui.shifted = false;
        ui.recorded = false;
        ui.chooseSound(0, d6);
        if (!waitEdit() || ui.pianoMeta(0).kind != 4)
            return 371;
        const int base = 198 * 8;
        std::vector<std::array<float, 4096>> captures(4);
        for (int model = 0; model < 4; ++model) {
            ui.recorded = false;
            ui.hardwareAction(127, model == 0 ? 0 : 1);
            ui.commitPatch();
            if (!waitEdit() || ui.editRead(base + 18, 2) != model || ui.pianoFile(0) != d6 ||
                !ui.soundName(0).startsWith("Clav " + String::charToString('A' + model)))
                return 372;
            auto audio = strike(0, 60);
            if (audio.getMagnitude(0, 4096) < .00001f)
                return 373;
            std::copy_n(audio.getReadPointer(0), 4096, captures[model].begin());
            for (int j = 0; j < model; ++j) {
                float diff = 0.f;
                for (int k = 0; k < 4096; ++k)
                    diff = jmax(diff, std::abs(captures[j][k] - captures[model][k]));
                if (diff < .00001f)
                    return 374;
            }
        }
        const int initial = ui.editRead(base + 62, 3);
        for (int t = 1; t <= 8; ++t) {
            ui.recorded = false;
            ui.hardwareAction(128);
            ui.commitPatch();
            if (!waitEdit() || ui.editRead(base + 62, 3) != (initial + t) % 8 ||
                ui.editRead(base + 18, 2) != 3)
                return 375;
        }
        p.getStateInformation(saved);
        ui.hardwareAction(127, -3);
        ui.commitPatch();
        if (!waitEdit() || ui.editRead(base + 18, 2) != 0)
            return 376;
        p.setStateInformation(saved.getData(), (int)saved.getSize());
        if (!waitEdit() || ui.editRead(base + 18, 2) != 3 || ui.pianoFile(0) != d6)
            return 377;
        p.setStateInformation(original.getData(), (int)original.getSize());
        if (!waitEdit())
            return 378;
        std::cout << "PASS: Clav D6 four pickup models, eight Timbre settings and recall" << std::endl;
    }
}
