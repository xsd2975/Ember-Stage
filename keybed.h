// Included inside Face. The tiles use the same 6400 px elevation as keyBounds.
Image keybed = ImageCache::getFromMemory(BinaryData::keybed_png, BinaryData::keybed_pngSize);

void paintPressedKeys(Graphics &g) {
    Graphics::ScopedSaveState state(g);
    g.addTransform(projection(true));
    g.setOpacity(1.f);
    for (int pass = 0; pass < 2; ++pass)
        for (int n = 21; n <= 108; ++n)
            if (black(n) == (pass != 0) && p.lights[n].load()) {
                const int i = n - 21;
                g.drawImage(keybed, roundToInt(centres[i][0]) - 64, 980, 128, 800,
                            (i % 11) * 64, (i / 11) * 400, 64, 400);
            }
}
