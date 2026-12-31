    auto waitImport = [&] {
        if (!ui.libraryView.pendingPaths.isEmpty()) ui.libraryView.confirmStorage();
        auto timeout = Time::getMillisecondCounterHiRes() + 600000.;
        while (ui.importing && !ui.importing->done && Time::getMillisecondCounterHiRes() < timeout)
            Thread::sleep(5);
        if (!ui.importing) return true;
        if (!ui.importing->done || ui.importing->error.isNotEmpty()) {
            std::cerr << "Import timeout or failure: " << ui.importing->error << std::endl;
            return false;
        }
        ui.finishImport();
        return !ui.importing;
    };
    if (argc >= 3 && (String(argv[1]) == "--manager" || String(argv[1]) == "--imports")) {
        // Only run against a deliberately isolated test library.
        if (p.libraryPaths().root != root.getChildFile("Import Library")) return 940;
        using L = Face::Library;
        auto &lib = ui.libraryView;
        auto capture = [&](String name) {
            auto img = editor->createComponentSnapshot(editor->getLocalBounds(), true);
            FileOutputStream stream(root.getChildFile(name + ".png"));
            stream.setPosition(0);
            stream.truncate();
            return PNGImageFormat().writeImageToStream(img, stream);
        };
        for (int i = 2; i < argc; ++i) {
            if (i > 2 && String(argv[1]) == "--manager") break;
            StringArray paths = StringArray::fromTokens(String::fromUTF8(argv[i]), "|", "");
            if (!drop->isInterestedInFileDrag(paths)) return 941;
            drop->filesDropped(paths, 900, 420);
            if (!waitImport() || !waitEdit()) return 942;
            if (!lib.isVisible() || lib.page != L::manager)
                lib.open(L::manager);
            if (!capture("Imported-" + String(i))) return 943;
            std::cout << "Imported " << i << ": " << p.currentPreset() << std::endl;
            lib.close();
        }
        lib.open(L::manager);
        for (int k = 0; k < 4; ++k) {
            lib.importFilter = k;
            lib.populate(L::manager);
            int missing = 0;
            for (auto &item : lib.items) missing += item.detail.startsWith("Missing ");
            std::cout << "Category " << k << " / " << lib.items.size() << " / missing " << missing << std::endl;
            if (!capture("Category-" + String(k))) return 944;
            if (k == 3 && !lib.items.empty()) {
                lib.apply();
                if (!lib.inspector.isVisible() || lib.inspector.getText().isEmpty()) return 945;
                capture("Inspector");
                lib.hideInfo();
            }
        }
        // Exercise the same selection, preview and apply paths as a double-click.
        for (auto suffix : {"ns4p", "ns4o", "ns4n", "ns4y"}) {
            lib.open(L::manager);
            const bool live = String(suffix) == "ns4p";
            lib.importFilter = live ? 0 : 1;
            lib.populate(L::manager);
            for (int i = 0; i < (int)lib.hits.size(); ++i) {
                auto entry = lib.items[lib.hits[i]];
                if (!entry.file.hasFileExtension(suffix) || entry.detail.startsWith("Missing ") ||
                    (live && !entry.code.startsWith("Live "))) continue;
                lib.choice = i;
                lib.apply();
                if (!live) {
                    if (!lib.isVisible() || lib.page != L::parts || !lib.auditioning ||
                        lib.choice < 0 || lib.items[lib.hits[lib.choice]].file != entry.file) return 952;
                    lib.apply();
                }
                if (!waitEdit() || lib.isVisible()) return 953;
                if (live && (ui.presetKey() != entry.key || p.currentPreset() != entry.name)) return 954;
                std::cout << "PASS: load " << suffix << " " << entry.name << std::endl;
                break;
            }
        }
        // Factory programs with section ON and no explicit layer selection.
        // Check the processor's UI masks as well as the sound after recall.
        for (auto [name, mask] : {std::pair{"Burning Lead", 4}, {"Vox Rising Sun", 8},
                                  {"LoFi Piano", 1}, {"70s CP Strings", 5}, {"Tines Layer", 37}}) {
            lib.open(L::manager);
            for (int i = 0; i < (int)lib.hits.size(); ++i) {
                auto entry = lib.items[lib.hits[i]];
                if (entry.name != name || !entry.group.startsWith("Factory K ") ||
                    entry.detail.startsWith("Missing ")) continue;
                lib.choice = i;
                lib.apply();
                if (!waitEdit() || ui.presetKey() != entry.key || p.scene != 0 ||
                    p.layers[0] != mask || render(95).heldPeak <= 1.e-6f) return 955;
                std::cout << "PASS: factory layers " << name << " " << mask << std::endl;
                break;
            }
        }
        lib.open(L::manager);
        lib.search.setText("Royal Grand 3D C:11",false);
        lib.filter();
        if (!lib.hits.empty()) {
            lib.choice = 0;
            auto item = lib.items[lib.hits[0]];
            if (item.detail.startsWith("Missing ")) {
                lib.apply();
                if (!lib.isVisible() || p.busy()) return 946;
                std::cout << "Unresolved: " << item.detail << std::endl;
            } else {
                lib.toggleAt(0);
                lib.apply();
                if (!waitEdit() || ui.presetKey() != item.key || p.currentPreset() != "Royal Grand 3D") return 947;
                if (render(95).heldPeak <= 1.e-6f) return 948;
                MemoryBlock state;
                p.getStateInformation(state);
                if (p.openArtist(init).failed() || !waitEdit()) return 949;
                p.setStateInformation(state.getData(), (int)state.getSize());
                if (!waitEdit() || ui.presetKey() != item.key || render(95).heldPeak <= 1.e-6f) return 950;
                lib.open(L::favorites);
                if (lib.items.size() != 1 || lib.items.front().file != item.file) return 951;
                Face::catalogFile().deleteFile();
                std::cout << "PASS: C:11, favorites and project recall" << std::endl;
            }
        }
        if (String(argv[1]) == "--manager") {
            const File source(String::fromUTF8(argv[2]));
            if (!source.hasFileExtension("ns4p") || source.getSize() != 868) return 960;
            auto selectFile = [&](File f) {
                lib.open(L::manager);
                for (int i = 0; i < lib.count(1); ++i)
                    if (lib.items[lib.hits[i]].file == f) { lib.choice = i; lib.reveal(); return true; }
                return false;
            };
            if (argc > 3) {
                File archive(String::fromUTF8(argv[3]));
                drop->filesDropped({archive.getFullPathName()}, 900, 420);
                lib.dialogClick(2);
                lib.dialogClick(9);
                if (!waitImport() || !waitEdit() || lib.choice < 0) return 977;
                auto entry = lib.items[lib.hits[lib.choice]];
                if (!indexedFile(entry.file) || L::originalFile(entry) != archive) return 978;
                lib.apply();
                if (!waitEdit() || ui.presetKey() != entry.key || render(95).heldPeak <= 1.e-6f) return 979;
                auto piano = ui.pianoFile(0);
                if (!indexedFile(piano) || piano.getSize() >= 4096 || Face::pianoKindOf(piano) < 0) return 980;
                lib.open(L::pianos, 0);
                if (!std::any_of(lib.items.begin(), lib.items.end(), [&](auto &row) { return row.file == piano; })) return 981;
                std::cout << "PASS: linked archive, piano list and playback" << std::endl;
            }
            auto libraryRoot = p.libraryPaths().root;
            for (int mode : {1, 2}) {
                // Always move a new disposable test copy, never the CLI argument.
                TemporaryFile test(".ns4p");
                auto f = test.getFile();
                if (!source.copyFileTo(f)) return 961;
                drop->filesDropped({f.getFullPathName()}, 900, 420);
                if (lib.dialog != L::storage || ui.importing || lib.storageMode != 0) return 962;
                lib.dialogClick(mode + 1);
                capture("Storage-" + String(mode));
                lib.dialogClick(9);
                if (!waitImport() || !waitEdit() || f.existsAsFile() != (mode == 1)) return 963;
                auto file = File(p.artistPath());
                if (!indexedFile(file) || librarySize(file) != 868 || !selectFile(file)) return 964;
                auto item = lib.items[lib.hits[lib.choice]];
                if (!L::originalFile(item).hasIdenticalContentTo(source)) return 965;
                lib.openActions();
                capture("Manage");
                lib.dialogClick(2);
                lib.listName.setText("Practice", false);
                lib.dialogClick(9);
                if (lib.page != L::banks || lib.count(1) != 1 || !ui.catalog.lists["Practice"].contains(item.key)) return 966;
                lib.openActions();
                lib.dialogClick(2);
                lib.listName.setText("Stage", false);
                lib.dialogClick(12);
                lib.dialogClick(9);
                if (ui.catalog.lists.contains("Practice") || !ui.catalog.lists["Stage"].contains(item.key)) return 967;
                lib.openActions();
                lib.dialogClick(2);
                lib.listName.setText("Backup", false);
                lib.dialogClick(10);
                capture("Collection");
                lib.dialogClick(9);
                auto copy = lib.items[lib.hits[lib.choice]];
                if (copy.key == item.key || !copy.file.hasIdenticalContentTo(source)) return 968;
                lib.openActions();
                lib.dialogClick(4);
                if (ui.catalog.lists.contains("Backup")) return 969;
                if (!selectFile(file)) return 970;
                ui.setMemoryProtect(false);
                lib.openActions();
                lib.dialogClick(3);
                if (lib.dialog != L::bankEditor) return 971;
                lib.dialogClick(9);
                if (!ui.refreshBanks() || ui.bankEntries[lib.destination].patch.path != file.getFullPathName()) return 972;
                for (bool hide : {true,false}) {
                    if (!selectFile(file)) return 973;
                    lib.openActions();
                    lib.dialogClick(4);
                    lib.dialogClick(9);
                    lib.open(L::banks);
                    bool shown = false;
                    for (auto &v : lib.items) if (v.file == file && !v.group.startsWith("My / ")) shown = true;
                    if (shown == hide) return 974;
                }
                if (mode == 1 && (!f.deleteFile() || librarySize(file) || !selectFile(file) ||
                    !lib.items[lib.hits[lib.choice]].detail.startsWith("Missing "))) return 975;
                if (p.libraryPaths().root != libraryRoot) return 976;
                std::cout << "PASS: storage mode " << mode << ", collections, bank and restore" << std::endl;
            }
            Face::catalogFile().deleteFile();
        }
        std::cout << "PASS: window import" << std::endl;
        return 0;
    }
