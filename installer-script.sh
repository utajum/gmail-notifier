#!/bin/bash

# Colors for messages
GREEN=$'\033[0;32m'
RED=$'\033[0;31m'
BLUE=$'\033[0;34m'
YELLOW=$'\033[0;33m'
CYAN=$'\033[0;36m'
WHITE=$'\033[1;37m'
BOLD=$'\033[1;37m'
NC=$'\033[0m' # No Color
CHECK_MARK="${GREEN}✓${NC}"
CROSS_MARK="${RED}✗${NC}"

# Define paths
SCRIPT_DIR="$HOME/.local/bin"
CONFIG_DIR="$HOME/.config/gmail-notifier"
DESKTOP_FILE="$HOME/.config/autostart/gmail-notifier.desktop"
SCRIPT_PATH="$SCRIPT_DIR/gmail-notifier"
REPO_DIR="$(cd "$(dirname "$0")" && pwd)"
MIN_RUST="1.85"

# Show banner
show_banner() {
    cat << EOF
╔═════════════════════════════════════════════════════════╗
║                ⚡ GMAIL NOTIFIER FOR KDE ⚡             ║
║                                                         ║
║          _____                _ _                       ║
║         / ____|              (_) |                      ║
║        | |  __  _ __ ___   __ _| |                      ║
║        | | |_ || '_ \` _ \\ / _\` | |                      ║
║        | |__| || | | | | | (_| | |                      ║
║         \\_____||_| |_| |_|\\__,_|_|                      ║
║                                                         ║
║  ┌─────────┐  ┌─────────┐  ┌─────────┐                  ║
║  │ Google  │  │Workspace│  │  KDE    │                  ║
║  │ Monitor │  │ Notifier│  │ System  │                  ║
║  └─────────┘  └─────────┘  └─────────┘                  ║
║                                                         ║
║  📬 Monitor your Google Workspace email                ║
║  🔔 System tray notifications                          ║
║  🚀 No need to keep an email client open               ║
║  🔒 Secure password storage via system keyring            ║
║  🛠️ Github: https://github.com/utajum/gmail-notifier      ║
║  👨‍💻 Maintained & Enhanced by: utajum macedonia            ║
║     (Forked from P4NX0S © 2025 - CHILE)                  ║
║                                                         ║
╚═════════════════════════════════════════════════════════╝
EOF
}

# Show help
show_help() {
    cat << EOF
${CYAN}USAGE:${NC}
  $0 [OPTION]

${CYAN}DESCRIPTION:${NC}
  Installation/uninstallation script for Gmail Notifier.
  Automatically monitors your Google Workspace email and displays notifications.

${CYAN}OPTIONS:${NC}
  No arguments      Installs Gmail Notifier on the system
  -h, --help         Shows this help message
  -r, --remove       Uninstalls Gmail Notifier from the system
  -u, --uninstall    Alias for --remove

${CYAN}EXAMPLES:${NC}
  $0                 Installs Gmail Notifier
  $0 --help          Shows this help message
  $0 --remove        Uninstalls Gmail Notifier

${CYAN}NOTES:${NC}
  - The program is built from source with cargo (Rust $MIN_RUST or newer)
  - You need an app password for your Google account
  - You can find the application icon in the system tray
EOF
}

# Stop running Gmail Notifier processes
stop_running_instances() {
    # Match only the program itself, not other command lines that contain its name
    local patterns=("^([^ ]*/)?gmail-notifier( |$)")
    local found=0
    
    for pattern in "${patterns[@]}"; do
        if pgrep -f "$pattern" > /dev/null 2>&1; then
            found=1
            break
        fi
    done
    
    if [ $found -eq 1 ]; then
        echo -e "${BLUE}Stopping running Gmail Notifier instances...${NC}"
        
        # Try graceful termination first
        for pattern in "${patterns[@]}"; do
            pkill -f "$pattern" 2>/dev/null
        done
        
        # Wait up to 5 seconds for processes to terminate
        local waited=0
        while [ $waited -lt 5 ]; do
            local still_running=0
            for pattern in "${patterns[@]}"; do
                if pgrep -f "$pattern" > /dev/null 2>&1; then
                    still_running=1
                    break
                fi
            done
            
            if [ $still_running -eq 0 ]; then
                echo -e "  ${CHECK_MARK} Gmail Notifier stopped"
                return 0
            fi
            
            sleep 1
            waited=$((waited + 1))
        done
        
        # Force kill if still running
        echo -e "${YELLOW}Process didn't terminate gracefully, forcing...${NC}"
        for pattern in "${patterns[@]}"; do
            pkill -9 -f "$pattern" 2>/dev/null
        done
        sleep 1
        echo -e "  ${CHECK_MARK} Gmail Notifier force stopped"
    else
        echo -e "${BLUE}No running Gmail Notifier instances found.${NC}"
    fi
}

# True if rustc is at least $MIN_RUST
rust_is_recent() {
    local version
    version=$(rustc --version 2>/dev/null | awk '{print $2}')
    [ -n "$version" ] && [ "$(printf '%s\n%s\n' "$MIN_RUST" "$version" | sort -V | head -n1)" = "$MIN_RUST" ]
}

# Check the Rust toolchain, offer rustup if it is missing or too old
check_rust() {
    [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
    if command -v cargo &> /dev/null && rust_is_recent; then
        printf "  %-20s ${CHECK_MARK} %s\n" "rust" "$(rustc --version | awk '{print $2}')"
        return 0
    fi
    printf "  %-20s ${CROSS_MARK} %s\n" "rust" "Not found or older than $MIN_RUST"
    echo
    echo -e "${BLUE}Do you want to install Rust now with rustup (https://rustup.rs)? (y/n)${NC}"
    read -r INSTALL_RUST
    if [[ "$INSTALL_RUST" =~ ^[Yy]$ ]]; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
        . "$HOME/.cargo/env"
        if command -v cargo &> /dev/null && rust_is_recent; then
            echo -e "${GREEN}Rust installed successfully.${NC}"
            return 0
        fi
        echo -e "${RED}Error installing Rust. Aborting.${NC}"
        exit 1
    fi
    echo -e "${RED}Rust $MIN_RUST or newer is required to continue. Aborting.${NC}"
    exit 1
}

# Uninstall function
uninstall() {
    echo -e "${YELLOW}===== Uninstalling Gmail Notifier =====${NC}"
    
    # Stop any running instances
    stop_running_instances
    
    # Remove files and directories
    echo -e "${BLUE}Removing files...${NC}"
    
    # Remove the program
    if [ -f "$SCRIPT_PATH" ]; then
        rm "$SCRIPT_PATH"
        echo -e "  ${CHECK_MARK} Program removed"
    else
        echo -e "  ${CROSS_MARK} Program not found"
    fi
    
    # Remove desktop file
    if [ -f "$DESKTOP_FILE" ]; then
        rm "$DESKTOP_FILE"
        echo -e "  ${CHECK_MARK} Autostart file removed"
    else
        echo -e "  ${CROSS_MARK} Autostart file not found"
    fi
    
    # Remove start menu desktop file
    if [ -f "$HOME/.local/share/applications/gmail-notifier.desktop" ]; then
        rm "$HOME/.local/share/applications/gmail-notifier.desktop"
        echo -e "  ${CHECK_MARK} Start menu file removed"
    else
        echo -e "  ${CROSS_MARK} Start menu file not found"
    fi
    
    # Remove configuration directory
    if [ -d "$CONFIG_DIR" ]; then
        echo -e "${YELLOW}Do you want to delete all configuration data including your credentials? (y/n)${NC}"
        read -r DELETE_CONFIG
        
        if [[ "$DELETE_CONFIG" =~ ^[Yy]$ ]]; then
            rm -rf "$CONFIG_DIR"
            echo -e "  ${CHECK_MARK} Configuration directory removed"
        else
            echo -e "  ${CHECK_MARK} Configuration directory kept at $CONFIG_DIR"
        fi
    else
        echo -e "  ${CROSS_MARK} Configuration directory not found"
    fi
    
    echo -e "${GREEN}Uninstallation completed. Gmail Notifier has been removed from the system.${NC}"
    
    # Show banner at the end
    echo
    show_banner
    
    exit 0
}

# Installation function
install() {
    # Stop any running instances of Gmail Notifier
    stop_running_instances

    # Check system dependencies
    echo -e "${BLUE}Checking system dependencies...${NC}"
    echo

    # Detect package manager
    if command -v pacman &> /dev/null; then
        PKG_MANAGER="pacman"
        DEPS=("base-devel" "libnotify" "xdg-utils" "fontconfig" "libxkbcommon")
        CHECK_CMD="pacman -Q"
        INSTALL_CMD="sudo pacman -S --needed"
    elif command -v apt-get &> /dev/null; then
        PKG_MANAGER="apt"
        DEPS=("build-essential" "curl" "libnotify-bin" "xdg-utils" "fontconfig" "libxkbcommon0")
        CHECK_CMD="dpkg -l"
        INSTALL_CMD="sudo apt-get install -y"
    else
        echo -e "${RED}Unsupported package manager. Please install dependencies manually.${NC}"
        exit 1
    fi

    MISSING=()
    
    # Table header
    printf "  %-20s %-10s\n" "Dependency" "Status"
    printf "  %-20s %-10s\n" "------------" "------"

    for dep in "${DEPS[@]}"; do
        if $CHECK_CMD "$dep" &> /dev/null; then
            printf "  %-20s ${CHECK_MARK} %s\n" "$dep" "Installed"
        else
            printf "  %-20s ${CROSS_MARK} %s\n" "$dep" "Not found"
            MISSING+=("$dep")
        fi
    done
    
    echo

    if [ ${#MISSING[@]} -ne 0 ]; then
        echo -e "${RED}The following dependencies are required:${NC}"
        for dep in "${MISSING[@]}"; do
            echo -e "  - $dep"
        done
        
        echo -e "${BLUE}Do you want to install these dependencies now? (y/n)${NC}"
        read -r INSTALL_DEPS
        
        if [[ "$INSTALL_DEPS" =~ ^[Yy]$ ]]; then
            echo -e "${BLUE}Installing dependencies...${NC}"
            $INSTALL_CMD "${MISSING[@]}"
            if [ $? -ne 0 ]; then
                echo -e "${RED}Error installing dependencies. Aborting.${NC}"
                exit 1
            fi
            echo -e "${GREEN}Dependencies installed successfully.${NC}"
        else
            echo -e "${RED}Dependencies are required to continue. Aborting.${NC}"
            exit 1
        fi
    else
        echo -e "${GREEN}All dependencies are installed.${NC}"
    fi

    # Check the Rust toolchain
    echo
    echo -e "${BLUE}Checking the Rust toolchain...${NC}"
    check_rust
    echo

    # Create installation directories
    echo -e "${BLUE}Creating installation directories...${NC}"
    mkdir -p "$SCRIPT_DIR"
    mkdir -p "$CONFIG_DIR"
    
    cd "$REPO_DIR" || exit 1
    if [ ! -f "Cargo.toml" ]; then
        echo -e "  ${CROSS_MARK} Cargo.toml not found"
        echo -e "${RED}Make sure you are running this script from the gmail-notifier directory.${NC}"
        exit 1
    fi

    # Build the program
    echo -e "${BLUE}Building Gmail Notifier (this can take a few minutes)...${NC}"
    cargo build --release --locked
    if [ $? -eq 0 ]; then
        echo -e "  ${CHECK_MARK} Build finished"
    else
        echo -e "  ${CROSS_MARK} Build failed"
        exit 1
    fi

    # Install the program
    echo -e "${BLUE}Copying application files...${NC}"
    command install -m 755 target/release/gmail-notifier "$SCRIPT_PATH"
    if [ $? -eq 0 ]; then
        echo -e "  ${CHECK_MARK} Program installed at $SCRIPT_PATH"
    else
        echo -e "  ${CROSS_MARK} Error installing the program"
        exit 1
    fi
    
    # Copy the Gmail icon
    if [ -f "assets/gmail.png" ]; then
        cp assets/gmail.png "$CONFIG_DIR/gmail.png"
        if [ $? -eq 0 ]; then
            echo -e "  ${CHECK_MARK} Gmail icon copied to $CONFIG_DIR/gmail.png"
        else
            echo -e "  ${CROSS_MARK} Error copying the Gmail icon"
        fi
    else
        echo -e "  ${YELLOW}Gmail icon not found in assets/, notifications will use fallback icon${NC}"
    fi

    # Create .desktop file for autostart
    echo -e "${BLUE}Creating .desktop file for autostart...${NC}"
    mkdir -p "$HOME/.config/autostart"
    
    cat > "$DESKTOP_FILE" << EOF
[Desktop Entry]
Name=Gmail Notifier
Comment=Gmail Notifier for KDE
Exec=$SCRIPT_PATH
Icon=$CONFIG_DIR/gmail.png
Terminal=false
Type=Application
Categories=Network;Email;
StartupNotify=true
X-GNOME-Autostart-enabled=true
EOF

    if [ $? -eq 0 ]; then
        echo -e "  ${CHECK_MARK} .desktop file created at $DESKTOP_FILE"
    else
        echo -e "  ${CROSS_MARK} Error creating the .desktop file"
        exit 1
    fi

    # Create .desktop file for start menu
    echo -e "${BLUE}Creating .desktop file for start menu...${NC}"
    mkdir -p "$HOME/.local/share/applications"
    
    cat > "$HOME/.local/share/applications/gmail-notifier.desktop" << EOF
[Desktop Entry]
Name=Gmail Notifier
Comment=Gmail Notifier for KDE
Exec=$SCRIPT_PATH
Icon=$CONFIG_DIR/gmail.png
Terminal=false
Type=Application
Categories=Network;Email;
StartupNotify=true
EOF

    if [ $? -eq 0 ]; then
        echo -e "  ${CHECK_MARK} .desktop file for start menu created"
    else
        echo -e "  ${CROSS_MARK} Error creating the .desktop file for start menu"
        exit 1
    fi

    echo -e "${GREEN}Installation completed successfully!${NC}"
    echo
    
    # Information about app passwords
    cat << EOF
${YELLOW}===========================================================${NC}
  ${BOLD}IMPORTANT: About App Passwords${NC}
  
  Gmail Notifier needs an "App Password" to work:
  
  1. Go to your Google Account > Security
  2. Enable "2-Step Verification" if you haven't already
  3. Find "App passwords"
  4. Create a new password for "Mail" > "Other"
     (naming it "Gmail Notifier")
  
  This specific password will allow you to connect securely
  without using your main Google password.
${YELLOW}===========================================================${NC}
EOF

    echo -e "${BLUE}Do you want to start Gmail Notifier now? (y/n)${NC}"
    read -r START_NOW

    if [[ "$START_NOW" =~ ^[Yy]$ ]]; then
        echo -e "${BLUE}Starting Gmail Notifier...${NC}"
        nohup "$SCRIPT_PATH" >/dev/null 2>&1 &
        if [ $? -eq 0 ]; then
            echo -e "${GREEN}Gmail Notifier is running in the system tray.${NC}"
            echo -e "${BLUE}A window will open to configure your account.${NC}"
        else
            echo -e "${RED}Error starting Gmail Notifier.${NC}"
            echo -e "${YELLOW}Try running it manually with the command 'gmail-notifier'${NC}"
        fi
    else
        echo -e "${BLUE}You can start Gmail Notifier later by running:${NC}"
        echo -e "  ${GREEN}gmail-notifier${NC}"
    fi
    
    # Show banner at the end
    echo
    show_banner
}

# Check arguments
case "$1" in
    -h|--help)
        show_banner
        echo
        show_help
        ;;
    -r|--remove|-u|--uninstall)
        show_banner
        echo
        uninstall
        ;;
    *)
        show_banner
        echo
        install
        ;;
esac
