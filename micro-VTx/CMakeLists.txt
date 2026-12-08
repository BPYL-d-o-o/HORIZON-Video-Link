cmake_minimum_required(VERSION 3.13)
# micro-VTx: the Horizon transmitter firmware (radio_firmware/src, the same code as air_radio / hat_tx) built for the
# micro-VTx's RP2354A (2 MB in-package flash): LR2021 on the Horizon HAT's GPIOs, the Luckfox Pico Mini (RV1103) as the
# host on a PIO SPI slave (mode 0). The RP2354A has no USB on this board: the RV1103 flashes it over SWD
# (luckfox_image/rp2354_update.sh, at boot when the firmware changed). Pins: radio_firmware/src/board.h, HZ_BOARD 5.
#
#   cmake -S micro-VTx -B micro-VTx/build -G Ninja -DCMAKE_BUILD_TYPE=Release && ninja -C micro-VTx/build
#   -> micro-VTx/build/micro_vtx.elf (.bin, .uf2)
#
# Radio settings, slots and over-the-air format are the shared ones (radio_firmware/src, format/README.md).

set(PICO_BOARD pico2 CACHE STRING "Board")  # RP2350A package; the flash size is set below
set(HZ_FW_SRC ${CMAKE_CURRENT_LIST_DIR}/../radio_firmware)
include(${HZ_FW_SRC}/pico_sdk_import.cmake)

project(micro_vtx C CXX ASM)
set(CMAKE_C_STANDARD 11)
pico_sdk_init()

file(GLOB LR20XX_SRC ${HZ_FW_SRC}/third_party/lr20xx_driver/src/*.c)

# Firmware identity (W line git=, the identity frame hz_vtx reads): HZ_FW_GIT from the environment, else "unknown".
if(NOT "$ENV{HZ_FW_GIT}" STREQUAL "")
    set(HZ_FW_GIT "$ENV{HZ_FW_GIT}")
else()
    set(HZ_FW_GIT "unknown")
endif()
message(STATUS "micro_vtx firmware identity: git=${HZ_FW_GIT}")
set_source_files_properties(${HZ_FW_SRC}/src/common.c PROPERTIES COMPILE_DEFINITIONS "HZ_FW_GIT=\"${HZ_FW_GIT}\"")

# Boot RF frequency: 915 MHz for the micro boards (radio_firmware/src/link_config.h default: 868). TX and RX must agree.
set(HZ_FREQ_HZ 915000000 CACHE STRING "boot frequency in Hz")
if(HZ_FREQ_HZ)
    add_compile_definitions(HZ_FREQ_HZ=${HZ_FREQ_HZ}u)
endif()

# Boot TX power (0.5 dBm units, -19..44). Default -19 = -9.5 dBm, the LR2021 minimum, as the Air: the board is powered
# over the Luckfox's USB port. Raise it at run time (the setup site's Pair page, service.sh power, hz_vtx --tx-power),
# or build with e.g. -DHZ_MICRO_VTX_TX_POWER=44 for a supply that carries the PA current.
set(HZ_MICRO_VTX_TX_POWER -19 CACHE STRING "micro_vtx boot TX power, 0.5 dBm units (-19..44)")

set(S ${HZ_FW_SRC}/src)
add_executable(micro_vtx ${S}/main.c ${S}/common.c ${S}/tx.c ${S}/rx.c ${S}/radio.c ${S}/radio_hal.c
               ${S}/usb_descriptors.c ${LR20XX_SRC})
target_include_directories(micro_vtx PRIVATE ${S} ${HZ_FW_SRC}/third_party/lr20xx_driver/inc)
target_compile_definitions(micro_vtx PRIVATE LR2021 PICO_STDIO_USB_STDOUT_TIMEOUT_US=2000
                           HZ_FW_TARGET="micro_vtx" HZ_BOARD=5 PICO_FLASH_SIZE_BYTES=2097152
                           LIVE_TX HZ_HOST_PIO TX_POWER_HALF_DBM=\(${HZ_MICRO_VTX_TX_POWER}\)
                           USBD_MANUFACTURER="BPYL" USBD_PRODUCT="Horizon micro-VTx radio"
                           PICO_STDIO_USB_USE_DEFAULT_DESCRIPTORS=0)
# 160 MHz, as the Air (the same Luckfox host): radio SPI exactly 16 MHz (160 / 10, the LR2021's limit), and the PIO host
# link answers sooner after each SCK edge. PLL: 12 MHz x 120 = 1440 MHz VCO / 3 / 3.
target_compile_definitions(micro_vtx PRIVATE SYS_CLK_HZ=160000000 PLL_SYS_VCO_FREQ_HZ=1440000000
                           PLL_SYS_POSTDIV1=3 PLL_SYS_POSTDIV2=3)
target_compile_options(micro_vtx PRIVATE -O2)
target_link_libraries(micro_vtx pico_stdlib pico_unique_id hardware_spi hardware_exception hardware_watchdog
                      hardware_dma hardware_pio hardware_flash)
pico_enable_stdio_usb(micro_vtx 1)
pico_enable_stdio_uart(micro_vtx 0)
pico_add_extra_outputs(micro_vtx)
