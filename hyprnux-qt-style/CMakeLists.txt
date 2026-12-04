cmake_minimum_required(VERSION 3.21)
project(hyprnux-qt-style VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_AUTOMOC ON)
set(CMAKE_AUTORCC ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

# 6 builds the style Qt 6 apps load; 5 builds the same style for Qt 5 apps
# (widgets only: no glass for Qt Quick content, see README "Qt 5").
set(HYPRNUX_QT_MAJOR 6 CACHE STRING "Qt major version to build the style for (5 or 6)")
set_property(CACHE HYPRNUX_QT_MAJOR PROPERTY STRINGS 5 6)

if(HYPRNUX_QT_MAJOR STREQUAL "6")
    # Quick/QuickWidgets: glass for Qt Quick content, src/quick.h (Breeze, the base
    # style, links QtQuick already).
    find_package(Qt6 6.5 REQUIRED COMPONENTS Widgets Quick QuickWidgets)
    set(HX_QUICK ON)
elseif(HYPRNUX_QT_MAJOR STREQUAL "5")
    find_package(Qt5 5.15 REQUIRED COMPONENTS Widgets)
    set(HX_QUICK OFF)
else()
    message(FATAL_ERROR "HYPRNUX_QT_MAJOR must be 5 or 6, not ${HYPRNUX_QT_MAJOR}")
endif()

# Families are picked up by glob: a new family file under src/ is built
# without touching this list (CONFIGURE_DEPENDS re-checks the glob at
# each build).
file(GLOB_RECURSE HX_SOURCES CONFIGURE_DEPENDS
    ${CMAKE_CURRENT_SOURCE_DIR}/src/*.cpp
    ${CMAKE_CURRENT_SOURCE_DIR}/src/*.h)
# Exactly one of the two: the Qt Quick glass, or its no-op stand-in.
if(HX_QUICK)
    list(FILTER HX_SOURCES EXCLUDE REGEX "/src/quick-off\\.cpp$")
else()
    list(FILTER HX_SOURCES EXCLUDE REGEX "/src/quick\\.cpp$")
endif()

add_library(hyprnux-style MODULE ${HX_SOURCES} src/resources.qrc)
set_target_properties(hyprnux-style PROPERTIES PREFIX "" OUTPUT_NAME "hyprnux")
target_include_directories(hyprnux-style PRIVATE src)
target_link_libraries(hyprnux-style PRIVATE Qt::Widgets)
if(HX_QUICK)
    target_link_libraries(hyprnux-style PRIVATE Qt::Quick Qt::QuickWidgets)
    target_compile_definitions(hyprnux-style PRIVATE HX_HAVE_QUICK=1)
endif()
target_compile_options(hyprnux-style PRIVATE -Wall -Wextra)

# `<prefix>/<plugins>/styles`; override for a distro layout or a test prefix.
# Qt 5 sets no QT5_INSTALL_PLUGINS: its default is Arch's Qt 5 plugin folder.
if(HYPRNUX_QT_MAJOR STREQUAL "6")
    set(HX_DEFAULT_INSTALL_DIR "${QT6_INSTALL_PLUGINS}/styles")
else()
    set(HX_DEFAULT_INSTALL_DIR "lib/qt/plugins/styles")
endif()
set(HYPRNUX_QT_STYLE_INSTALL_DIR "${HX_DEFAULT_INSTALL_DIR}" CACHE STRING
    "Where the style plugin is installed (relative to CMAKE_INSTALL_PREFIX or absolute)")
install(TARGETS hyprnux-style LIBRARY DESTINATION "${HYPRNUX_QT_STYLE_INSTALL_DIR}")
