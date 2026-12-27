import 'dart:convert';
import 'package:flutter/foundation.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:agni_college_bus_tracker/models/announcement.dart';
import 'package:agni_college_bus_tracker/models/user.dart';
import 'package:agni_college_bus_tracker/services/api_service.dart';
import 'package:agni_college_bus_tracker/services/auth_service.dart';

class AnnouncementService extends ChangeNotifier {
  static const _announcementsKey = 'announcements';
  final AuthService _authService;
  List<Announcement> _announcements = [];
  AnnouncementService(this._authService);

  List<Announcement> get announcements => _announcements;
  String get _storageKey =>
      '${_announcementsKey}_${_authService.currentUser?.id ?? 'anonymous'}';

  Future<void> initialize() async {
    _announcements = [];
    notifyListeners();
    try {
      final List<dynamic> data = await ApiService.get('/announcements');
      _announcements = data
          .map((e) => Announcement.fromJson(e as Map<String, dynamic>))
          .toList();
      await _saveAnnouncements();
    } catch (e) {
      debugPrint(
          'Error loading announcements from backend, falling back to local SharedPreferences: $e');
      final prefs = await SharedPreferences.getInstance();
      final announcementsJson = prefs.getString(_storageKey);

      if (announcementsJson != null) {
        try {
          final List decoded = json.decode(announcementsJson);
          _announcements =
              decoded.map((e) => Announcement.fromJson(e)).toList();
        } catch (ex) {
          debugPrint('Error loading local announcements: $ex');
        }
      }
    }
    notifyListeners();
  }

  List<Announcement> getAnnouncementsForRole(UserRole role) {
    return _announcements.where((a) {
      if (a.target == AnnouncementTarget.all) return true;
      switch (role) {
        case UserRole.student:
          return a.target == AnnouncementTarget.students;
        case UserRole.staff:
          return a.target == AnnouncementTarget.staff;
        case UserRole.driver:
          return a.target == AnnouncementTarget.drivers;
        default:
          return true;
      }
    }).toList();
  }

  Future<void> addAnnouncement(
      Announcement announcement, List<User> allUsers) async {
    String targetRole = 'all';
    if (announcement.target == AnnouncementTarget.students) {
      targetRole = 'student';
    } else if (announcement.target == AnnouncementTarget.staff) {
      targetRole = 'staff';
    } else if (announcement.target == AnnouncementTarget.drivers) {
      targetRole = 'driver';
    }

    final created = await ApiService.createAnnouncement(
      announcement.title,
      announcement.message,
      targetRole,
    );

    if (created != null) {
      try {
        final List<dynamic> data = await ApiService.get('/announcements/');
        _announcements = data
            .map((e) => Announcement.fromJson(e as Map<String, dynamic>))
            .toList();
        await _saveAnnouncements();
      } catch (e) {
        debugPrint('Error refreshing announcements: $e');
        _announcements.insert(0, Announcement.fromJson(created));
        await _saveAnnouncements();
      }
    } else {
      _announcements.insert(0, announcement);
      await _saveAnnouncements();
    }

    // Notifications are handled by the backend via WebSocket + FCM push.
    // No local notifications needed here to avoid duplicate alerts on the creator's device.
  }

  Future<void> deleteAnnouncement(String id, {required bool globally}) async {
    final announcementId = int.tryParse(id);
    if (announcementId == null) {
      throw StateError('This announcement cannot be deleted while offline.');
    }
    final deleted = globally
        ? await ApiService.deleteAnnouncement(announcementId)
        : await ApiService.dismissAnnouncement(announcementId);
    if (!deleted) {
      throw StateError('Could not delete the announcement. Please try again.');
    }

    _announcements.removeWhere((a) => a.id == id);
    await _saveAnnouncements();
    notifyListeners();
  }

  void clearForLogout() {
    _announcements = [];
    notifyListeners();
  }

  Future<void> _saveAnnouncements() async {
    final prefs = await SharedPreferences.getInstance();
    final announcementsJson =
        json.encode(_announcements.map((e) => e.toJson()).toList());
    await prefs.setString(_storageKey, announcementsJson);
  }
}
