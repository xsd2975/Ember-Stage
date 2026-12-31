    // Temporary files only. Test the same mouse targets as the shipping editor.
    {
        auto &lib = ui.libraryView;
        using L = Face::Library;
        auto press = [&](Rectangle<float> box, int clicks = 1) {
            auto pt = box.getCentre();
            auto e = MouseEvent(Desktop::getInstance().getMainMouseSource(), pt, ModifierKeys::leftButtonModifier,
                                1.f, 0, 0, 0, 0, &lib, &lib, Time(), pt, Time(), clicks, false);
            lib.mouseDown(e);
            lib.mouseUp(e);
        };
        auto homeKey = ui.presetKey();
        selectView(Face::starButton);
        if (homeKey.isEmpty() || !ui.catalog.stars.contains(homeKey) || lib.isVisible())
            return 901;
        Face::PresetCatalog other(Face::catalogFile());
        if (other.stars.size() != 1 || !other.stars.contains(homeKey))
            return 902;
        selectView(Face::presetButton);
        if (p.hasInit()) {
            lib.search.setText("bryn arp city", false);
            lib.filter();
            if (lib.hits.size() != 1)
                return 903;
            press(L::starBox(0));
            if (ui.catalog.stars.size() != 2 || !lib.isVisible() || p.busy())
                return 904;
        }
        press(L::tab(L::user));
        if (lib.count(1) != 7 || lib.groups[1] != "Init" || lib.items.front().code != "INIT")
            return 927;
        press(L::footer(2));
        if (!lib.isVisible() || lib.count(1) != 7)
            return 928;
        snapshot("User-preview");
        press(L::starBox(2));
        if (other.change(Face::PresetCatalog::mark, "combo:4").failed() ||
            !ui.catalog.read() || !ui.catalog.stars.contains("combo:1") || !ui.catalog.stars.contains("combo:4"))
            return 905;
        press(L::tab(L::favorites));
        if (lib.page != L::favorites || lib.count(1) != (p.hasInit() ? 4 : 3))
            return 906;
        snapshot("Favorites-preview");
        lib.search.setText("combi", false);
        lib.filter();
        if (lib.count(1) != 2)
            return 907;
        const int firstCombo = lib.items[lib.hits[0]].index;
        const int secondCombo = lib.items[lib.hits[1]].index;
        press(L::row(false, 0), 2);
        if (lib.isVisible() || !waitEdit() || p.presetIndex != firstCombo)
            return 908;
        snapshot("Favorites-toolbar");
        selectView(6);
        if (!waitEdit() || p.presetIndex != secondCombo)
            return 909;
        selectView(4);
        if (!waitEdit() || p.presetIndex != firstCombo)
            return 910;
        selectView(Face::presetButton);
        if (lib.page != L::favorites)
            return 911;
        press(L::starBox(lib.choice));
        if (ui.catalog.stars.contains("combo:" + String(firstCombo)))
            return 912;
        lib.close();
        TemporaryFile custom(".emberpreset");
        ui.presetFile(custom.getFile(), true);
        auto key = Face::userKey(custom.getFile());
        if (ui.presetKey() != key || !ui.catalog.files.contains(custom.getFile().getFullPathName()))
            return 913;
        selectView(Face::starButton);
        if (!ui.catalog.stars.contains(key))
            return 914;
        MemoryBlock savedUser;
        p.getStateInformation(savedUser);
        if (p.openArtist(init).failed() || !waitEdit() || ui.presetKey() != homeKey)
            return 915;
        p.setStateInformation(savedUser.getData(), (int)savedUser.getSize());
        if (!waitEdit() || ui.presetKey() != key)
            return 921;
        if (p.openArtist(init).failed() || !waitEdit())
            return 922;
        lib.open(L::user);
        if (lib.count(1) != 8 || lib.items[lib.hits[7]].key != key)
            return 929;
        press(L::row(true, 1));
        if (lib.count(1) != 7)
            return 930;
        press(L::row(true, 2));
        if (lib.count(1) != 1 || lib.items[lib.hits[0]].key != key)
            return 916;
        press(L::loadBox());
        if (!waitEdit() || ui.presetKey() != key)
            return 917;
        lib.open(L::user);
        press(L::footer(2));
        if (lib.count(1) != 7 || ui.catalog.stars.contains(key) || !custom.getFile().existsAsFile())
            return 918;
        lib.close();
        auto marker = ui.scopeBox().getCentre();
        click(marker.x, marker.y - 52);
        if (lib.isVisible() || lib.programPage() != L::artists)
            return 931;
        if (p.openArtist(init).failed() || !waitEdit())
            return 919;
        if (!Face::catalogFile().deleteFile() || !ui.catalog.read())
            return 920;
        std::cout << "PASS: program favorites, shared catalog, filtered stepping and user file links" << std::endl;
    }
    if (argc == 2 && String(argv[1]) == "--favorites")
        return 0;
