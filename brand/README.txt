BRAND FOLDER (decision 0022)

The visible brand lives here and nowhere else in the code:
  brand.json   product   the name shown in the window title, the page list, menus,
                         About and the start-up check screen
               dataFolder  the user data folder name (Linux ~/.local/share/<dataFolder>,
                         Windows %APPDATA%\<dataFolder>)
  mark.svg     the logo (page list, start-up screen) and the source of the app icons

To rename the product:
  1. Edit brand.json and replace mark.svg.
  2. Set "productName" in src-tauri/tauri.conf.json to the same product name (the
     installer identity; the build stops with a message while the two differ).
  3. Run "just icons" to make the window and installer icons from mark.svg.
The mark is a lucide icon (ISC licence) on the theme's primary blue until a real logo exists.
