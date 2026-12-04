cmake_minimum_required(VERSION 3.13)
# micro-VRx: the Horizon receiver firmware (radio_firmware/src, the same code as hat_rx / ground_unit) built for the
# micro-VRx board: RP2354A (2 MB in-package flash) + bare LR2021, USB only, RECEIVE ONLY (no RFO -> VR_PA inductor).
# Pins and the receive-only switches: radio_firmware/src/board.h, HZ_BOARD 6.
#
#   cmake -S micro-VRx -B micro-VRx/build -G Ninja -DCMAKE_BUILD_TYPE=Release && ninja -C micro-VRx/build
#   -> micro-VRx/build/micro_vrx.uf2 (.elf, .bin)
#
# Radio settings, slots and over-the-air format are the shared ones (radio_firmware/src, format/README.md).

set(PICO_BOARD pico2 CACHE STRING "Board")  # RP2350A package; the flash size is set below
set(HZ_FW_SRC ${CMAKE_CURRENT_LIST_DIR}/../radio_firmware)
include(${HZ_FW_SRC}/pico_sdk_import.cmake)

project(micro_vrx C CXX ASM)
set(CMAKE_C_STANDARD 11)
pico_sdk_init()

file(GLOB LR20XX_SRC ${HZ_FW_SRC}/third_party/lr20xx_driver/src/*.c)

# Firmware identity (W line git=): HZ_FW_GIT from the environment, else "unknown".
if(NOT "$ENV{HZ_FW_GIT}" STREQUAL "")
    set(HZ_FW_GIT "$ENV{HZ_FW_GIT}")
else()
    set(HZ_FW_GIT "unknown")
endif()
message(STATUS "micro_vrx firmware identity: git=${HZ_FW_GIT}")
set_source_files_properties(${HZ_FW_SRC}/src/common.c PROPERTIES COMPILE_DEFINITIONS "HZ_FW_GIT=\"${HZ_FW_GIT}\"")

# Boot RF frequency: 915 MHz for the micro boards (radio_firmware/src/link_config.h default: 868). TX and RX must agree.
set(HZ_FREQ_HZ 915000000 CACHE STRING "boot frequency in Hz")
if(HZ_FREQ_HZ)
    add_compile_definitions(HZ_FREQ_HZ=${HZ_FREQ_HZ}u)
endif()

set(S ${HZ_FW_SRC}/src)
add_executable(micro_vrx ${S}/main.c ${S}/common.c ${S}/tx.c ${S}/rx.c ${S}/radio.c ${S}/radio_hal.c
               ${S}/usb_descriptors.c ${LR20XX_SRC})
target_include_directories(micro_vrx PRIVATE ${S} ${HZ_FW_SRC}/third_party/lr20xx_driver/inc)
target_compile_definitions(micro_vrx PRIVATE LR2021 PICO_STDIO_USB_STDOUT_TIMEOUT_US=2000
                           HZ_FW_TARGET="micro_vrx" HZ_BOARD=6 PICO_FLASH_SIZE_BYTES=2097152
                           USBD_MANUFACTURER="BPYL" USBD_PRODUCT="Horizon micro-VRx receiver"
                           PICO_STDIO_USB_USE_DEFAULT_DESCRIPTORS=0)
target_compile_options(micro_vrx PRIVATE -O2)
# hardware_flash: the pairing profile at the end of the 2 MB flash (rx.c "Pairing profile")
target_link_libraries(micro_vrx pico_stdlib pico_unique_id hardware_spi hardware_exception hardware_watchdog
                      hardware_flash)
pico_enable_stdio_usb(micro_vrx 1)
pico_enable_stdio_uart(micro_vrx 0)
pico_add_extra_outputs(micro_vrx)
