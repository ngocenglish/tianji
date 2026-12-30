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
    name: "play_youtube",
    description:
      "Tìm và PHÁT NGAY bài hát, nhạc, MV hoặc video trên YouTube bằng cách mở thẳng video khớp nhất trong trình duyệt (không dừng lại ở trang danh sách tìm kiếm).",
    parameters: {
      type: "object",
      properties: {
        query: {
          type: "string",
          description: "Tên bài hát, ca sĩ hoặc nội dung video cần phát trên YouTube."
        },
        index: {
          type: "number",
          description: "Số thứ tự video trong danh sách kết quả (1 đến 5, mặc định 1)."
        }
      },
      required: ["query"]
    }
  },
  {
    type: "function",
    name: "media_control",
    description:
      "Điều khiển phát nhạc/video trên YouTube (tự động focus cửa sổ YouTube để gửi phím tắt chuẩn) hoặc trình phát Windows: chuyển bài/next bài tiếp theo trên YouTube (next_track), bài trước (prev_track), tạm dừng/phát tiếp (play_pause), dừng hẳn (stop), tua tới/nhanh (seek_forward), tua lùi (seek_backward), toàn màn hình (fullscreen), tắt tiếng video (mute_video).",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: [
            "play_pause",
            "next_track",
            "prev_track",
            "stop",
            "seek_forward",
            "seek_backward",
            "fullscreen",
            "mute_video"
          ],
          description: "Hành động điều khiển media."
        },
        steps: {
          type: "number",
          description: "Số nấc tua khi dùng seek_forward/seek_backward (1..6, mỗi nấc = 10 giây, mặc định 1)."
        }
      },
      required: ["action"]
    }
  },
  {
    type: "function",
    name: "browser_tab_action",
    description:
      "Điều khiển nhanh tab và trang đang mở trên trình duyệt (Chrome/Edge/YouTube): mở tab mới, đóng tab, chuyển tab kế/trước, mở lại tab vừa đóng, tải lại trang, quay lại/tiến tới, cuộn xuống/lên.",
    parameters: {
      type: "object",
      properties: {
        action: {
          type: "string",
          enum: [
            "new_tab",
            "close_tab",
            "next_tab",
            "prev_tab",
            "reopen_tab",
            "refresh",
            "back",
            "forward",
            "scroll_down",
            "scroll_up"
          ],
          description: "Hành động tab/cuộn trang trên trình duyệt."
        }
      },
      required: ["action"]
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
      "Chụp ảnh màn hình chính có đánh số Set-of-Mark ([1], [2], [3]...) lên các nút bấm, ô nhập, liên kết, tab đang hiển thị kèm bảng danh sách phần tử để dùng click_element / type_into_element. Luôn gọi hàm này trước khi thao tác GUI trên màn hình.",
    parameters: {
      type: "object",
      properties: {
        include_ui_elements: {
          type: "boolean",
          description: "Có quét UI Automation và đánh số Set-of-Mark hay không (mặc định true)."
        }
      }
    }
  },
  {
    type: "function",
    name: "click_element",
    description:
      "Nhấp chuột chính xác vào phần tử đã đánh số [id] trên ảnh Set-of-Mark mới nhất từ capture_screen_context (chính xác hơn đoán tọa độ pixel). Sau khi click tự động chụp lại màn hình mới để kiểm chứng.",
    parameters: {
      type: "object",
      properties: {
        id: {
          type: "number",
          description: "Số thứ tự phần tử [id] từ bảng Set-of-Mark mới nhất."
        },
        action: {
          type: "string",
          enum: ["click", "double_click", "right_click"],
          description: "Loại nhấp chuột (mặc định click)."
        }
      },
      required: ["id"]
    }
  },
  {
    type: "function",
    name: "type_into_element",
    description:
      "Nhấp vào ô nhập liệu đã đánh số [id] trên ảnh Set-of-Mark, tùy chọn xóa nội dung cũ, dán văn bản tiếng Việt Unicode, và tùy chọn nhấn Enter. Sau khi gõ tự động chụp lại màn hình mới để kiểm chứng.",
    parameters: {
      type: "object",
      properties: {
        id: {
          type: "number",
          description: "Số thứ tự ô nhập liệu [id] từ bảng Set-of-Mark mới nhất."
        },
        text: {
          type: "string",
          description: "Văn bản cần nhập (hỗ trợ tiếng Việt đầy đủ)."
        },
        clear_first: {
          type: "boolean",
          description: "Có nhấn Ctrl+A xóa nội dung cũ trước khi gõ hay không (mặc định true)."
        },
        press_enter: {
          type: "boolean",
          description: "Có nhấn Enter sau khi nhập xong hay không (mặc định false)."
        }
      },
      required: ["id", "text"]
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
    name: "remember_fact",
    description:
      "Lưu ghi nhớ dài hạn về sở thích, thói quen, tên riêng, đường dẫn thư mục làm việc hoặc thông tin quan trọng của chủ nhân.",
    parameters: {
      type: "object",
      properties: {
        key: { type: "string", description: "Khóa ngắn gọn (ví dụ: nhac_yeu_thich, thu_muc_du_an)." },
        value: { type: "string", description: "Nội dung cần ghi nhớ." },
        category: { type: "string", description: "Nhóm ghi nhớ: preference, habit, project, profile." }
      },
      required: ["key", "value"]
    }
  },
  {
    type: "function",
    name: "recall_memory",
    description: "Tra cứu các ghi nhớ dài hạn đã lưu về chủ nhân theo từ khóa (để trống để xem gần nhất).",
    parameters: {
      type: "object",
      properties: {
        query: { type: "string", description: "Từ khóa tìm kiếm." }
      }
    }
  },
  {
    type: "function",
    name: "save_routine",
    description: "Lưu một thói quen/macro nhiều bước để lần sau gọi chạy tức thì không cần suy luận.",
    parameters: {
      type: "object",
      properties: {
        name: { type: "string", description: "Tên thói quen." },
        triggers: {
          type: "array",
          items: { type: "string" },
          description: "Các câu khẩu lệnh kích hoạt tiếng Việt."
        },
        steps: {
          type: "array",
          items: { type: "object" },
          description: "Danh sách bước { tool, args }."
        }
      },
      required: ["name", "triggers", "steps"]
    }
  },
  {
    type: "function",
    name: "run_routine",
    description: "Chạy ngay một thói quen/macro đã lưu theo id hoặc tên.",
    parameters: {
      type: "object",
      properties: {
        name_or_id: { type: "string", description: "ID hoặc tên routine." }
      },
      required: ["name_or_id"]
    }
  },
  {
    type: "function",
    name: "browser_navigate",
    description: "Điều hướng tab đang mở trong Chrome chế độ Skydive (CDP :9222) tới một URL http/https.",
    parameters: {
      type: "object",
      properties: {
        url: { type: "string", description: "URL đầy đủ bắt đầu bằng https:// hoặc http://." }
      },
      required: ["url"]
    }
  },
  {
    type: "function",
    name: "browser_read_page",
    description: "Đọc trực tiếp DOM các nút, liên kết, ô nhập trên tab đang mở của Chrome Skydive (CDP :9222) kèm số thứ tự [id].",
    parameters: {
      type: "object",
      properties: {
        limit: { type: "number", description: "Số phần tử tối đa (mặc định 50)." }
      }
    }
  },
  {
    type: "function",
    name: "browser_click",
    description: "Click trực tiếp phần tử web DOM [id] từ browser_read_page trong Chrome Skydive (CDP :9222).",
    parameters: {
      type: "object",
      properties: {
        id: { type: "number", description: "ID phần tử web từ browser_read_page." }
      },
      required: ["id"]
    }
  },
  {
    type: "function",
    name: "browser_type",
    description: "Nhập văn bản trực tiếp vào ô input/textarea web DOM [id] từ browser_read_page trong Chrome Skydive (CDP :9222).",
    parameters: {
      type: "object",
      properties: {
        id: { type: "number", description: "ID ô nhập từ browser_read_page." },
        text: { type: "string", description: "Nội dung cần nhập." },
        clear_first: { type: "boolean", description: "Xóa nội dung cũ trước khi nhập (mặc định true)." },
        press_enter: { type: "boolean", description: "Nhấn Enter / submit form sau khi nhập (mặc định false)." }
      },
      required: ["id", "text"]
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
