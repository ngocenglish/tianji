export interface FunctionToolDeclaration {
  type: "function";
  name: string;
  description: string;
  parameters: {
    type: "object";
    properties: Record<string, unknown>;
    required?: string[];
  };
}

export const TIANJI_TOOLS: FunctionToolDeclaration[] = [
  {
    type: "function",
    name: "get_system_info",
    description:
      "Lấy thông tin hệ thống Windows hiện tại: giờ địa phương, độ phân giải màn hình chính, tiêu đề cửa sổ đang hoạt động, danh sách tối đa 15 cửa sổ đang mở, và xem trước clipboard.",
    parameters: {
      type: "object",
      properties: {}
    }
  },
  {
    type: "function",
    name: "open_application",
    description:
      "Mở ứng dụng Windows theo tên thân thiện tiếng Việt hoặc tiếng Anh (ví dụ: chrome, edge, notepad, calc, máy tính, explorer, thư mục, vscode, code, powershell, cmd, settings, cài đặt, paint, taskmgr, word, excel, spotify) hoặc tên file .exe hợp lệ.",
    parameters: {
      type: "object",
      properties: {
        app_name: {
          type: "string",
          description: "Tên ứng dụng cần mở."
        }
      },
      required: ["app_name"]
    }
  },
  {
    type: "function",
    name: "open_url",
    description:
      "Mở một đường dẫn web (http:// hoặc https://) bằng trình duyệt mặc định.",
    parameters: {
      type: "object",
      properties: {
        url: {
          type: "string",
          description: "URL đầy đủ bắt đầu bằng https:// hoặc http://."
        }
      },
      required: ["url"]
    }
  },
  {
    type: "function",
    name: "manage_window",
    description:
      "Điều khiển cửa sổ ứng dụng đang mở (đưa lên trước, thu nhỏ, phóng to, khôi phục) theo một phần tiêu đề cửa sổ.",
    parameters: {
      type: "object",
      properties: {
        title_query: {
          type: "string",
          description: "Từ khóa xuất hiện trong tiêu đề cửa sổ."
        },
        action: {
          type: "string",
          enum: ["focus", "minimize", "maximize", "restore"],
          description: "Hành động đối với cửa sổ."
        }
      },
      required: ["title_query", "action"]
    }
  },
  {
    type: "function",
    name: "set_volume",
    description: "Điều chỉnh âm lượng hệ thống Windows.",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: ["mute_toggle", "up", "down"],
          description: "Tắt/bật tiếng, tăng hoặc giảm âm lượng."
        },
        steps: {
          type: "number",
          description: "Số nấc tăng/giảm (từ 1 đến 15, mặc định 3)."
        }
      },
      required: ["action"]
    }
  },
  {
    type: "function",
    name: "clipboard_tool",
    description: "Đọc hoặc ghi văn bản vào clipboard (hỗ trợ tiếng Việt Unicode).",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: ["read", "write"],
          description: "read để đọc, write để ghi."
        },
        text: {
          type: "string",
          description: "Nội dung văn bản cần ghi vào clipboard khi action='write'."
        }
      },
      required: ["action"]
    }
  },
  {
    type: "function",
    name: "search_files",
    description:
      "Tìm kiếm tệp tin hoặc thư mục trong Desktop, Documents, Downloads hoặc Home.",
    parameters: {
      type: "object",
      properties: {
        query: {
          type: "string",
          description: "Từ khóa tên tệp (không phân biệt hoa thường)."
        },
        folder: {
          type: "string",
          enum: ["Desktop", "Documents", "Downloads", "Home"],
          description: "Thư mục gốc để tìm (mặc định Documents)."
        }
      },
      required: ["query"]
    }
  },
  {
    type: "function",
    name: "capture_screen_context",
    description:
      "Chụp ảnh màn hình chính hiện tại (gửi ngay khung hình vào phiên live) và tùy chọn đọc danh sách phần tử UI Automation của cửa sổ đang mở kèm tọa độ chuẩn hóa 0..1000. Luôn gọi hàm này trước khi định vị nút bấm hoặc đánh dấu vị trí trên màn hình.",
    parameters: {
      type: "object",
      properties: {
        include_ui_elements: {
          type: "boolean",
          description: "Có trích xuất danh sách nút/ô nhập từ Windows UI Automation hay không (mặc định true)."
        }
      }
    }
  },
  {
    type: "function",
    name: "highlight_screen_region",
    description:
      "Vẽ vòng linh trận cổ phong phát sáng để chỉ dẫn hoặc đánh dấu một vị trí trên màn hình mà không click chuột. Tọa độ dùng thang chuẩn hóa 0..1000 (0,0 góc trên trái; 1000,1000 góc dưới phải).",
    parameters: {
      type: "object",
      properties: {
        x: {
          type: "number",
          description: "Tọa độ ngang chuẩn hóa 0..1000."
        },
        y: {
          type: "number",
          description: "Tọa độ dọc chuẩn hóa 0..1000."
        },
        label: {
          type: "string",
          description: "Chú thích ngắn hiển thị cạnh linh trận."
        },
        style: {
          type: "string",
          enum: ["point", "region", "click", "warn"],
          description: "Kiểu hiển thị linh trận (mặc định 'point')."
        },
        duration_ms: {
          type: "number",
          description: "Thời gian hiển thị tính bằng ms (mặc định 2600)."
        }
      },
      required: ["x", "y", "label"]
    }
  },
  {
    type: "function",
    name: "mouse_action",
    description:
      "Điều khiển chuột Windows tại tọa độ chuẩn hóa 0..1000 (tự động vẽ linh trận báo hiệu trước khi click). Tôn trọng kill-switch nếu chủ nhân giành lại chuột.",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: ["move", "click", "double_click", "right_click", "scroll"],
          description: "Hành động chuột."
        },
        x: {
          type: "number",
          description: "Tọa độ ngang chuẩn hóa 0..1000."
        },
        y: {
          type: "number",
          description: "Tọa độ dọc chuẩn hóa 0..1000."
        },
        scroll_delta: {
          type: "number",
          description: "Độ cuộn chuột khi action='scroll' (dương cuộn lên, âm cuộn xuống, ví dụ -360)."
        },
        label: {
          type: "string",
          description: "Nhãn ngắn mô tả mục tiêu hiển thị trên linh trận."
        }
      },
      required: ["action", "x", "y"]
    }
  },
  {
    type: "function",
    name: "keyboard_action",
    description:
      "Gõ văn bản (hỗ trợ đầy đủ tiếng Việt qua clipboard tạm) hoặc nhấn tổ hợp phím (enter, escape, tab, backspace, ctrl+c, ctrl+v, ctrl+a, ctrl+s, ctrl+z, ctrl+w, ctrl+t, ctrl+l, alt+tab, alt+f4, win+d).",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: ["type_text", "press_keys"],
          description: "type_text để nhập văn bản, press_keys để bấm phím/tổ hợp phím."
        },
        text: {
          type: "string",
          description: "Văn bản cần gõ khi action='type_text'."
        },
        keys: {
          type: "string",
          description: "Tên phím hoặc tổ hợp phím khi action='press_keys', ví dụ 'enter' hoặc 'ctrl+l'."
        }
      },
      required: ["action"]
    }
  },
  {
    type: "function",
    name: "run_safe_command",
    description:
      "Chạy lệnh PowerShell Windows. Các lệnh chỉ đọc an toàn sẽ chạy ngay; lệnh thay đổi hệ thống sẽ yêu cầu chủ nhân thẩm duyệt; lệnh phá hủy/lấy mật khẩu sẽ bị chặn cứng.",
    parameters: {
      type: "object",
      properties: {
        command: {
          type: "string",
          description: "Câu lệnh PowerShell cần thực thi."
        }
      },
      required: ["command"]
    }
  }
];
