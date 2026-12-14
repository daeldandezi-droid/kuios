cmake_minimum_required(VERSION 3.20)
project(kui-init LANGUAGES C)

set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)

# Static linking for initramfs
set(CMAKE_EXE_LINKER_FLAGS "${CMAKE_EXE_LINKER_FLAGS} -static")
set(CMAKE_C_FLAGS "${CMAKE_C_FLAGS} -ffunction-sections -fdata-sections -Os")
set(CMAKE_EXE_LINKER_FLAGS "${CMAKE_EXE_LINKER_FLAGS} -Wl,--gc-sections")

# Output directories
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR})
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR})

# kui-init main
add_executable(kui-init src/main.c)
target_link_libraries(kui-init)

# kui-hwdetect
add_executable(kui-hwdetect src/hwdetect.c)
target_link_libraries(kui-hwdetect)

# kui-fsck
add_executable(kui-fsck src/fsck.c)
target_link_libraries(kui-fsck)

# Install
install(TARGETS kui-init kui-hwdetect kui-fsck
    RUNTIME DESTINATION bin
    LIBRARY DESTINATION lib/kui
)

# Package
include(CPack)
set(CPACK_GENERATOR "TGZ")
set(CPACK_PACKAGE_NAME "kui-init")
set(CPACK_PACKAGE_VERSION "0.1.0")